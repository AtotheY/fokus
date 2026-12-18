//! One pending request per helper. Answers never leave this process.
use crate::{sudoku, Action, GroupEdit, Rules, Step};
use chrono::{Local, TimeZone};
use serde_json::{json, Value};

#[derive(Default)]
pub struct Gate {
    pending: Option<Challenge>,
    penalty: i64,
    change: Option<(Value, i64)>,
}

struct Challenge {
    action: Value,
    id: String,
    question: String,
    answer: i64,
    level: i64,
    solved: usize,
    steps: Vec<Step>,
    puzzle: Option<sudoku::Puzzle>,
    expires: i64,
}

impl Challenge {
    fn roll(&mut self, blanks: u8) {
        self.id = format!("{:016x}", fastrand::u64(..));
        if let Some(size) = self.steps[self.solved].sudoku_size() {
            self.puzzle = Some(sudoku::generate(size, blanks));
            return;
        }
        self.puzzle = None;
        let a = fastrand::i64(12..=20 + 8 * self.level);
        let b = fastrand::i64(3..=4 + 3 * self.level);
        let c = fastrand::i64(11..=49);
        (self.question, self.answer) = match self.level {
            1..=2 => (format!("{a} + {b}"), a + b),
            3..=5 => (format!("{a} × {b}"), a * b),
            6..=8 => (format!("({a} × {b}) − {c}"), a * b - c),
            _ => (format!("({a} × {b}) + {c}²"), a * b + c * c),
        };
    }
}

pub enum Decision {
    Apply(Action),
    Prompt(Value),
}

impl Gate {
    pub fn check(&mut self, req: Value, rules: &Rules, now: i64) -> Result<Decision, String> {
        let parse = |v| serde_json::from_value::<Action>(v).map_err(|e| e.to_string());
        if req["type"] == "answer" {
            let q = self.pending.as_mut().ok_or("Request access again.")?;
            if now >= q.expires || req["id"].as_str() != Some(&q.id) {
                return Err("Question expired. Request access again.".into());
            }
            if now >= self.penalty {
                let correct = match &q.puzzle {
                    Some(p) => req["answer"] == json!(p.solution),
                    None => req["answer"].as_i64().ok_or("Enter a whole number.")? == q.answer,
                };
                if correct {
                    q.solved += 1;
                    if q.solved == q.steps.len() {
                        let done = self.pending.take().unwrap();
                        return Ok(Decision::Apply(parse(done.action)?));
                    }
                    if q.puzzle.is_none() {
                        q.level = (q.level + 1).min(10);
                    }
                } else {
                    self.penalty = now + 15;
                    if q.puzzle.is_none() {
                        q.level = (q.level - 1).max(1);
                    }
                }
                q.roll(rules.blanks);
            }
        } else {
            let action = parse(req.clone())?;
            let at = Local.timestamp_opt(now, 0).single().ok_or("Invalid time")?;
            if matches!(action, Action::Break { .. }) {
                let mut preview = rules.clone();
                preview.apply(action, now)?;
                let steps = rules.steps();
                let extra: i64 = steps
                    .iter()
                    .map(|s| match s {
                        Step::Sudoku6 => 300,
                        Step::Sudoku9 => 900,
                        _ => 0,
                    })
                    .sum();
                let mut q = Challenge {
                    action: req,
                    id: String::new(),
                    question: String::new(),
                    answer: 0,
                    level: i64::from(rules.difficulty.clamp(1, 10)),
                    solved: 0,
                    steps,
                    puzzle: None,
                    expires: now + 600 + extra,
                };
                q.roll(rules.blanks);
                self.pending = Some(q);
            } else {
                let changes_lock = match &action {
                    Action::Lock {
                        sequence,
                        difficulty,
                        blanks,
                    } => {
                        !sequence.starts_with(&rules.steps())
                            || *difficulty < rules.difficulty
                            || *blanks < rules.blanks
                    }
                    Action::Math {
                        questions,
                        difficulty,
                    } => {
                        rules.steps().iter().any(|s| s.is_sudoku())
                            || *questions < rules.questions
                            || *difficulty < rules.difficulty
                    }
                    _ => false,
                };
                let weakens = changes_lock
                    || matches!(
                        action,
                        Action::FinishEarly
                            | Action::EndFocus
                            | Action::Schedule { .. }
                            | Action::Group {
                                change: GroupEdit::Delete { .. }
                                    | GroupEdit::Toggle { enabled: false, .. }
                                    | GroupEdit::SetDefault { enabled: false, .. }
                                    | GroupEdit::RemoveSite { .. }
                                    | GroupEdit::RemoveApp { .. }
                            }
                            | Action::Remove { .. }
                    )
                    || matches!(action, Action::Focus { minutes } if now + i64::from(minutes) * 60 < rules.manual_end(now))
                    || matches!(action, Action::Pomodoro { focus_minutes, break_minutes, sessions } if {
                        let next = crate::Pomodoro { started_at: now, focus_minutes, break_minutes, sessions };
                        rules.focusing(at) && (next.end() < rules.manual_end(now) || sessions > 1)
                    });
                if rules.strict_until(at).is_some()
                    && (weakens || matches!(action, Action::Strict { enabled: false }))
                {
                    return Err("This change is locked until the strict session ends.".into());
                }
                if weakens && rules.focusing(at) {
                    let when = match &self.change {
                        Some((old, deadline)) if *old == req && now < deadline + 600 => *deadline,
                        _ => now + 1800,
                    };
                    if now < when {
                        self.change = Some((req, when));
                        return Err(format!("Protected session. Repeat this change in {} min, within a 10-minute window. A different protected request resets the wait.",(when-now+59)/60));
                    }
                }
                self.change = None;
                self.pending = None;
                return Ok(Decision::Apply(action));
            }
        }
        let q = self.pending.as_ref().unwrap();
        let mut prompt = json!({"id":q.id, "solved":q.solved, "count":q.steps.len(),
            "steps":q.steps, "kind":q.steps[q.solved], "wait":(self.penalty-now).max(0)});
        if let Some(p) = &q.puzzle {
            prompt["board"] = json!(p.clues);
            prompt["size"] = json!(p.size.side());
            prompt["boxRows"] = json!(p.size.box_rows());
            prompt["boxCols"] = json!(p.size.box_cols());
        } else {
            prompt["question"] = json!(q.question);
            prompt["level"] = json!(q.level);
        }
        Ok(Decision::Prompt(json!({"challenge":prompt})))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Rules {
        let mut r = Rules::default();
        r.schedule.enabled = false;
        r.focus_until = 5000;
        r
    }
    fn begin() -> Value {
        json!({"type":"break","site":null,"minutes":5})
    }
    fn answer(g: &Gate) -> Value {
        let q = g.pending.as_ref().unwrap();
        json!({"type":"answer","id":q.id,"answer":q.answer})
    }
    #[test]
    fn penalty_survives_reopen_and_answers_are_single_use() {
        let mut g = Gate::default();
        let r = session();
        g.check(begin(), &r, 1).unwrap();
        let mut wrong = answer(&g);
        wrong["answer"] = json!(999999);
        g.check(wrong, &r, 2).unwrap();
        assert_eq!(g.pending.as_ref().unwrap().level, 6);
        g.check(begin(), &r, 3).unwrap();
        let first = answer(&g);
        g.check(first.clone(), &r, 16).unwrap();
        assert_eq!(g.pending.as_ref().unwrap().solved, 0);
        g.check(first.clone(), &r, 17).unwrap();
        assert!(g.check(first, &r, 18).is_err());
        let second = answer(&g);
        g.check(second, &r, 19).unwrap();
        let last = answer(&g);
        assert!(matches!(
            g.check(last.clone(), &r, 20),
            Ok(Decision::Apply(Action::Break {
                minutes: 5,
                site: None
            }))
        ));
        assert!(g.check(last, &r, 21).is_err());
    }
    #[test]
    fn delayed_changes_and_expired_questions() {
        let r = session();
        let mut g = Gate::default();
        g.check(begin(), &r, 2).unwrap();
        let a = answer(&g);
        assert!(g.check(a, &r, 602).is_err());
        let stop = json!({"type":"endFocus"});
        assert!(g.check(stop.clone(), &r, 100).is_err());
        assert!(g.check(stop.clone(), &r, 1899).is_err());
        assert!(matches!(
            g.check(stop, &r, 1900),
            Ok(Decision::Apply(Action::EndFocus))
        ));
    }
    #[test]
    fn strict_session_rejects_weakening_until_end_even_during_a_break() {
        let mut r = session();
        r.strict_mode = true;
        r.break_until = 3500;
        let mut g = Gate::default();
        for action in [
            json!({"type":"strict","enabled":false}),
            json!({"type":"endFocus"}),
            json!({"type":"group","change":{"op":"toggle","id":1,"enabled":false}}),
            json!({"type":"math","questions":1,"difficulty":1}),
        ] {
            for now in [100, 2000, 4999] {
                assert!(
                    matches!(g.check(action.clone(), &r, now), Err(error) if error.contains("strict session"))
                );
            }
        }
        let focus = json!({"type":"focus","minutes":1});
        assert!(
            matches!(g.check(focus.clone(), &r, 2000), Err(error) if error.contains("strict session"))
        );
        assert!(matches!(
            g.check(focus, &r, 4999),
            Ok(Decision::Apply(Action::Focus { minutes: 1 }))
        ));
        assert!(matches!(
            g.check(begin(), &r, 2000),
            Ok(Decision::Prompt(_))
        ));
        assert!(matches!(
            g.check(json!({"type":"strict","enabled":false}), &r, 5000),
            Ok(Decision::Apply(Action::Strict { enabled: false }))
        ));
        let pomo = json!({"type":"pomodoro","focusMinutes":25,"breakMinutes":5,"sessions":4});
        assert!(
            matches!(g.check(pomo.clone(), &r, 2000), Err(error) if error.contains("strict session"))
        );
        assert!(matches!(
            g.check(pomo, &r, 5000),
            Ok(Decision::Apply(Action::Pomodoro {
                focus_minutes: 25,
                break_minutes: 5,
                sessions: 4
            }))
        ));
    }
    #[test]
    fn configured_count_and_level() {
        let mut r = session();
        assert!(r
            .apply(
                Action::Math {
                    questions: 0,
                    difficulty: 8
                },
                1
            )
            .is_err());
        r.apply(
            Action::Math {
                questions: 1,
                difficulty: 10,
            },
            1,
        )
        .unwrap();
        let mut g = Gate::default();
        g.check(begin(), &r, 1).unwrap();
        assert_eq!(g.pending.as_ref().unwrap().level, 10);
        let a = answer(&g);
        assert!(matches!(g.check(a, &r, 3), Ok(Decision::Apply(_))));
    }

    #[test]
    fn mixed_lock_is_atomic_and_wrong_grid_retains_progress() {
        let mut r = session();
        let mut g = Gate::default();
        for sequence in [vec![], vec![Step::Sudoku; 11]] {
            assert!(r
                .apply(
                    Action::Lock {
                        sequence,
                        difficulty: 7,
                        blanks: 8
                    },
                    1
                )
                .is_err());
        }
        r.apply(
            Action::Lock {
                sequence: vec![Step::Math, Step::Sudoku, Step::Sudoku],
                difficulty: 7,
                blanks: 10,
            },
            1,
        )
        .unwrap();
        assert!(g
            .check(json!({"type":"math","questions":3,"difficulty":7}), &r, 1)
            .is_err());
        assert!(g
            .check(
                json!({"type":"lock","sequence":["sudoku"],"difficulty":7,"blanks":6}),
                &r,
                1
            )
            .is_err());
        g.check(begin(), &r, 2).unwrap();
        let first = answer(&g);
        let Ok(Decision::Prompt(v)) = g.check(first, &r, 3) else {
            panic!()
        };
        let q = &v["challenge"];
        assert_eq!(q["kind"], "sudoku");
        assert!(q.get("solution").is_none() && q.get("answer").is_none());
        let bad = json!({"type":"answer","id":q["id"],"answer":[1,2]});
        let Ok(Decision::Prompt(v)) = g.check(bad, &r, 4) else {
            panic!()
        };
        assert_eq!(v["challenge"]["wait"], 15);
        assert_eq!(v["challenge"]["solved"], 1);
        let solve = |gate: &Gate| {
            let item = gate.pending.as_ref().unwrap();
            json!({"type":"answer","id":item.id,"answer":item.puzzle.as_ref().unwrap().solution})
        };
        let second = solve(&g);
        assert!(matches!(
            g.check(second.clone(), &r, 18),
            Ok(Decision::Prompt(_))
        ));
        assert!(matches!(
            g.check(second.clone(), &r, 19),
            Ok(Decision::Prompt(_))
        ));
        assert!(g.check(second, &r, 20).is_err());
        let last = solve(&g);
        assert!(matches!(
            g.check(last, &r, 21),
            Ok(Decision::Apply(Action::Break {
                minutes: 5,
                site: None
            }))
        ));
    }

    #[test]
    fn bigger_sudoku_steps_return_sized_boards_and_enforce_weakening_protection() {
        let mut r = session();
        let mut g = Gate::default();
        r.apply(
            Action::Lock {
                sequence: vec![Step::Sudoku6, Step::Sudoku9],
                difficulty: 7,
                blanks: 10,
            },
            1,
        )
        .unwrap();
        // Downgrading 6x6/9x9 to math or smaller Sudoku during focus is protected.
        assert!(g
            .check(json!({"type":"math","questions":2,"difficulty":7}), &r, 1)
            .is_err());
        assert!(g
            .check(
                json!({"type":"lock","sequence":["sudoku","sudoku6"],"difficulty":7,"blanks":10}),
                &r,
                1
            )
            .is_err());

        let Ok(Decision::Prompt(v)) = g.check(begin(), &r, 2) else {
            panic!()
        };
        let q = &v["challenge"];
        assert_eq!(q["kind"], "sudoku6");
        assert_eq!(q["size"], 6);
        assert_eq!(q["boxRows"], 2);
        assert_eq!(q["boxCols"], 3);
        assert_eq!(q["board"].as_array().unwrap().len(), 36);

        let solve = |gate: &Gate| {
            let item = gate.pending.as_ref().unwrap();
            json!({"type":"answer","id":item.id,"answer":item.puzzle.as_ref().unwrap().solution})
        };
        let first = solve(&g);
        let Ok(Decision::Prompt(v)) = g.check(first, &r, 3) else {
            panic!()
        };
        let q = &v["challenge"];
        assert_eq!(q["kind"], "sudoku9");
        assert_eq!(q["size"], 9);
        assert_eq!(q["boxRows"], 3);
        assert_eq!(q["boxCols"], 3);
        assert_eq!(q["board"].as_array().unwrap().len(), 81);

        let second = solve(&g);
        assert!(matches!(
            g.check(second, &r, 4),
            Ok(Decision::Apply(Action::Break {
                minutes: 5,
                site: None
            }))
        ));
    }
}
