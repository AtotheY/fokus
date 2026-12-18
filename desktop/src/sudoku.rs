//! Sudoku generator for 4×4, 6×6 and 9×9 boards.
//! Generates on demand with a bitmask + MRV solver and stops counting at the second solution.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Mini,
    Medium,
    Classic,
}

impl Size {
    pub const fn side(self) -> usize {
        match self {
            Self::Mini => 4,
            Self::Medium => 6,
            Self::Classic => 9,
        }
    }

    pub const fn box_rows(self) -> usize {
        match self {
            Self::Mini | Self::Medium => 2,
            Self::Classic => 3,
        }
    }

    pub const fn box_cols(self) -> usize {
        match self {
            Self::Mini => 2,
            Self::Medium | Self::Classic => 3,
        }
    }

    pub const fn cells(self) -> usize {
        let s = self.side();
        s * s
    }

    /// Maps the shared Sudoku difficulty tier (6 = light, 8 = standard, 10 = hard)
    /// to the target number of blank cells for each board size.
    pub const fn target_blanks(self, tier: u8) -> usize {
        match (self, tier) {
            (Self::Mini, 6) => 6,
            (Self::Mini, 8) => 8,
            (Self::Mini, _) => 10,
            (Self::Medium, 6) => 16,
            (Self::Medium, 8) => 20,
            (Self::Medium, _) => 24,
            (Self::Classic, 6) => 38,
            (Self::Classic, 8) => 46,
            (Self::Classic, _) => 54,
        }
    }
}

pub struct Puzzle {
    pub size: Size,
    pub clues: Vec<u8>,
    pub solution: Vec<u8>,
}

struct Solver {
    size: Size,
    side: usize,
    box_rows: usize,
    box_cols: usize,
    boxes_per_row: usize,
    all_mask: u16,
    board: Vec<u8>,
    rows: [u16; 9],
    cols: [u16; 9],
    boxes: [u16; 9],
}

impl Solver {
    fn from_board(size: Size, board: Vec<u8>) -> Self {
        let side = size.side();
        let box_rows = size.box_rows();
        let box_cols = size.box_cols();
        let boxes_per_row = side / box_cols;
        let all_mask = (1u16 << side) - 1;
        let mut solver = Self {
            size,
            side,
            box_rows,
            box_cols,
            boxes_per_row,
            all_mask,
            board: vec![0; size.cells()],
            rows: [0; 9],
            cols: [0; 9],
            boxes: [0; 9],
        };
        for (i, &d) in board.iter().enumerate() {
            if d != 0 {
                solver.place(i, d);
            }
        }
        solver
    }

    #[inline]
    fn coords(&self, i: usize) -> (usize, usize, usize) {
        let r = i / self.side;
        let c = i % self.side;
        let b = (r / self.box_rows) * self.boxes_per_row + (c / self.box_cols);
        (r, c, b)
    }

    #[inline]
    fn place(&mut self, i: usize, digit: u8) {
        let (r, c, b) = self.coords(i);
        let bit = 1u16 << (digit - 1);
        self.board[i] = digit;
        self.rows[r] |= bit;
        self.cols[c] |= bit;
        self.boxes[b] |= bit;
    }

    #[inline]
    fn remove(&mut self, i: usize, digit: u8) {
        let (r, c, b) = self.coords(i);
        let bit = !(1u16 << (digit - 1));
        self.board[i] = 0;
        self.rows[r] &= bit;
        self.cols[c] &= bit;
        self.boxes[b] &= bit;
    }

    #[inline]
    fn candidates(&self, i: usize) -> u16 {
        let (r, c, b) = self.coords(i);
        self.all_mask & !(self.rows[r] | self.cols[c] | self.boxes[b])
    }

    fn pick_mrv(&self) -> Option<(usize, u16)> {
        let mut best: Option<(usize, u16, u32)> = None;
        for (i, &v) in self.board.iter().enumerate() {
            if v != 0 {
                continue;
            }
            let mask = self.candidates(i);
            let count = mask.count_ones();
            if count == 0 {
                return Some((i, 0));
            }
            if count == 1 {
                return Some((i, mask));
            }
            if best.is_none_or(|(_, _, b)| count < b) {
                best = Some((i, mask, count));
            }
        }
        best.map(|(i, mask, _)| (i, mask))
    }

    fn fill_random(&mut self) -> bool {
        let Some((i, mut mask)) = self.pick_mrv() else {
            return true;
        };
        if mask == 0 {
            return false;
        }
        let mut digits = [0u8; 9];
        let mut len = 0;
        while mask != 0 {
            let bit = mask.trailing_zeros() as u8;
            digits[len] = bit + 1;
            len += 1;
            mask &= mask - 1;
        }
        fastrand::shuffle(&mut digits[..len]);
        for &d in &digits[..len] {
            self.place(i, d);
            if self.fill_random() {
                return true;
            }
            self.remove(i, d);
        }
        false
    }

    fn count_solutions(&mut self, limit: u8) -> u8 {
        let Some((i, mut mask)) = self.pick_mrv() else {
            return 1;
        };
        if mask == 0 {
            return 0;
        }
        let mut count = 0;
        while mask != 0 {
            let d = mask.trailing_zeros() as u8 + 1;
            mask &= mask - 1;
            self.place(i, d);
            count += self.count_solutions(limit - count);
            self.remove(i, d);
            if count >= limit {
                break;
            }
        }
        count
    }

    /// Counts how many cells remain unsolved after exhausting pure naked singles.
    /// Higher values indicate puzzles requiring hidden singles or deeper deduction.
    fn naked_singles_remaining(size: Size, clues: &[u8]) -> usize {
        let mut state = Self::from_board(size, clues.to_vec());
        loop {
            let mut progressed = false;
            for i in 0..state.size.cells() {
                if state.board[i] != 0 {
                    continue;
                }
                let mask = state.candidates(i);
                if mask.count_ones() == 1 {
                    let d = mask.trailing_zeros() as u8 + 1;
                    state.place(i, d);
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        state.board.iter().filter(|&&v| v == 0).count()
    }
}

pub fn generate(size: Size, tier: u8) -> Puzzle {
    let target = size.target_blanks(tier);
    let cells = size.cells();
    let want_nontrivial = size != Size::Mini && tier >= 10;
    let max_attempts = match (size, tier) {
        (Size::Mini, _) => 4,
        (Size::Medium, 10) => 16,
        (Size::Medium, _) => 6,
        (Size::Classic, 10) => 16,
        (Size::Classic, _) => 6,
    };

    let mut best: Option<(usize, usize, Vec<u8>, Vec<u8>)> = None;

    for _ in 0..max_attempts {
        let mut solver = Solver::from_board(size, vec![0; cells]);
        let filled = solver.fill_random();
        debug_assert!(filled);
        let solution = solver.board.clone();

        let mut order: Vec<usize> = (0..cells).collect();
        fastrand::shuffle(&mut order);

        let mut removed = 0;
        for i in order {
            let saved = solver.board[i];
            solver.remove(i, saved);
            if solver.count_solutions(2) == 1 {
                removed += 1;
                if removed == target {
                    break;
                }
            } else {
                solver.place(i, saved);
            }
        }

        let clues = solver.board;
        let complexity = if want_nontrivial && removed == target {
            Solver::naked_singles_remaining(size, &clues)
        } else {
            0
        };

        let is_better = best
            .as_ref()
            .is_none_or(|(best_removed, best_complexity, _, _)| {
                (removed, complexity) > (*best_removed, *best_complexity)
            });
        if is_better {
            best = Some((removed, complexity, clues, solution));
        }

        if removed == target && (!want_nontrivial || complexity > 0) {
            break;
        }
    }

    let (_, _, clues, solution) = best.expect("sudoku generator produces a board");
    Puzzle {
        size,
        clues,
        solution,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_solution(size: Size, solution: &[u8]) {
        let side = size.side();
        let box_rows = size.box_rows();
        let box_cols = size.box_cols();
        let expected: Vec<u8> = (1..=side as u8).collect();
        assert_eq!(solution.len(), size.cells());

        for r in 0..side {
            let mut row: Vec<u8> = (0..side).map(|c| solution[r * side + c]).collect();
            row.sort();
            assert_eq!(row, expected);
        }
        for c in 0..side {
            let mut col: Vec<u8> = (0..side).map(|r| solution[r * side + c]).collect();
            col.sort();
            assert_eq!(col, expected);
        }
        for br in (0..side).step_by(box_rows) {
            for bc in (0..side).step_by(box_cols) {
                let mut cells = Vec::with_capacity(side);
                for dr in 0..box_rows {
                    for dc in 0..box_cols {
                        cells.push(solution[(br + dr) * side + (bc + dc)]);
                    }
                }
                cells.sort();
                assert_eq!(cells, expected);
            }
        }
    }

    #[test]
    fn mini_boards_are_unique_and_valid() {
        for tier in [6, 8, 10] {
            for _ in 0..200 {
                let Puzzle {
                    size,
                    clues,
                    solution,
                } = generate(Size::Mini, tier);
                assert_eq!(size, Size::Mini);
                assert_eq!(
                    clues.iter().filter(|&&n| n == 0).count(),
                    Size::Mini.target_blanks(tier)
                );
                let mut solver = Solver::from_board(size, clues.clone());
                assert_eq!(solver.count_solutions(2), 1);
                for i in 0..size.cells() {
                    assert!(clues[i] == 0 || clues[i] == solution[i]);
                }
                assert_valid_solution(size, &solution);
            }
        }
    }

    #[test]
    fn medium_and_classic_boards_are_unique_valid_and_complex() {
        for (size, runs) in [(Size::Medium, 30), (Size::Classic, 10)] {
            for tier in [6, 8, 10] {
                let mut nontrivial = 0;
                for _ in 0..runs {
                    let Puzzle {
                        size: actual,
                        clues,
                        solution,
                    } = generate(size, tier);
                    assert_eq!(actual, size);
                    assert_eq!(
                        clues.iter().filter(|&&n| n == 0).count(),
                        size.target_blanks(tier)
                    );
                    let mut solver = Solver::from_board(size, clues.clone());
                    assert_eq!(solver.count_solutions(2), 1);
                    for i in 0..size.cells() {
                        assert!(clues[i] == 0 || clues[i] == solution[i]);
                    }
                    assert_valid_solution(size, &solution);
                    if Solver::naked_singles_remaining(size, &clues) > 0 {
                        nontrivial += 1;
                    }
                }
                if tier == 10 {
                    assert!(
                        nontrivial > 0,
                        "expected hard {:?} puzzles to require more than naked singles",
                        size
                    );
                }
            }
        }
    }
}
