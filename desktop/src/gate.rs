//! One pending request per helper. Answers never leave this process.
use crate::{Action, GroupEdit, Rules};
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
    solved: u8,
    expires: i64,
}

impl Challenge {
    fn roll(&mut self) {
        self.id = format!("{:016x}", fastrand::u64(..));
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
                if req["answer"].as_i64().ok_or("Enter a whole number.")? == q.answer {
                    q.solved += 1;
                    if q.solved == rules.questions.clamp(1, 10) {
                        let done = self.pending.take().unwrap();
                        return Ok(Decision::Apply(parse(done.action)?));
                    }
                    q.level = (q.level + 1).min(10);
                } else {
                    self.penalty = now + 15;
                    q.level = (q.level - 1).max(1);
                }
                q.roll();
            }
        } else {
            let action = parse(req.clone())?;
            let at = Local.timestamp_opt(now, 0).single().ok_or("Invalid time")?;
            if matches!(action, Action::Break { .. }) {
                let mut preview = rules.clone();
                preview.apply(action, now)?;
                let mut q = Challenge {
                    action: req,
                    id: String::new(),
                    question: String::new(),
                    answer: 0,
                    level: i64::from(rules.difficulty.clamp(1, 10)),
                    solved: 0,
                    expires: now + 600,
                };
                q.roll();
                self.pending = Some(q);
            } else {
                let weakens = matches!(action,Action::Math{questions,difficulty} if questions < rules.questions || difficulty < rules.difficulty)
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
                    || matches!(action,Action::Focus{minutes} if now+i64::from(minutes)*60 < rules.focus_until);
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
        Ok(Decision::Prompt(
            json!({"challenge":{"id":q.id,"question":q.question,
           "level":q.level,"solved":q.solved,"count":rules.questions.clamp(1,10),"wait":(self.penalty-now).max(0)}}),
        ))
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
}
