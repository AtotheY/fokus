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
    pub const fn checked_target_blanks(self, tier: u8) -> Option<usize> {
        match (self, tier) {
            (Self::Mini, 6) => Some(6),
            (Self::Mini, 8) => Some(8),
            (Self::Mini, 10) => Some(10),
            (Self::Medium, 6) => Some(16),
            (Self::Medium, 8) => Some(20),
            (Self::Medium, 10) => Some(24),
            (Self::Classic, 6) => Some(38),
            (Self::Classic, 8) => Some(46),
            (Self::Classic, 10) => Some(54),
            _ => None,
        }
    }

    pub const fn target_blanks(self, tier: u8) -> usize {
        match self.checked_target_blanks(tier) {
            Some(blanks) => blanks,
            None => match self {
                Self::Mini => 10,
                Self::Medium => 24,
                Self::Classic => 54,
            },
        }
    }

    pub const fn required_complexity(self, tier: u8) -> usize {
        match (self, tier) {
            (Self::Medium, 10) | (Self::Classic, 10) => 1,
            _ => 0,
        }
    }

    pub const fn default_max_attempts(self, tier: u8) -> usize {
        match (self, tier) {
            (Self::Mini, _) => 24,
            (Self::Medium, 10) => 96,
            (Self::Medium, _) => 24,
            (Self::Classic, 10) => 64,
            (Self::Classic, _) => 32,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenerationError {
    InvalidTier(u8),
    AttemptsExhausted {
        size: Size,
        tier: u8,
        attempts: usize,
    },
}

impl std::fmt::Display for GenerationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTier(tier) => write!(f, "Invalid Sudoku difficulty tier ({tier})."),
            Self::AttemptsExhausted {
                size,
                tier,
                attempts,
            } => write!(
                f,
                "Could not generate a {}×{} Sudoku for tier {tier} within {attempts} attempts.",
                size.side(),
                size.side()
            ),
        }
    }
}

impl std::error::Error for GenerationError {}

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

pub fn validate_puzzle(size: Size, tier: u8, clues: &[u8], solution: &[u8]) -> Result<(), String> {
    let target = size
        .checked_target_blanks(tier)
        .ok_or_else(|| format!("Invalid Sudoku tier {tier}."))?;
    let cells = size.cells();
    if clues.len() != cells || solution.len() != cells {
        return Err("Sudoku board size mismatch.".into());
    }
    let blanks = clues.iter().filter(|&&v| v == 0).count();
    if blanks != target {
        return Err(format!(
            "Sudoku blank count {blanks} did not match tier target {target}."
        ));
    }
    let side = size.side() as u8;
    for i in 0..cells {
        let s = solution[i];
        if s == 0 || s > side {
            return Err("Sudoku solution contains an out-of-range digit.".into());
        }
        if clues[i] != 0 && clues[i] != s {
            return Err("Sudoku clue disagrees with solution.".into());
        }
    }
    let mut check = Solver::from_board(size, clues.to_vec());
    if check.count_solutions(2) != 1 {
        return Err("Sudoku puzzle does not have a unique solution.".into());
    }
    let min_complexity = size.required_complexity(tier);
    if min_complexity > 0 && Solver::naked_singles_remaining(size, clues) < min_complexity {
        return Err("Sudoku puzzle did not meet required logical complexity.".into());
    }
    Ok(())
}

pub fn try_generate(size: Size, tier: u8) -> Result<Puzzle, GenerationError> {
    let max_attempts = size.default_max_attempts(tier);
    try_generate_with_limit(size, tier, max_attempts)
}

pub fn try_generate_with_limit(
    size: Size,
    tier: u8,
    max_attempts: usize,
) -> Result<Puzzle, GenerationError> {
    let target = size
        .checked_target_blanks(tier)
        .ok_or(GenerationError::InvalidTier(tier))?;
    let cells = size.cells();
    let min_complexity = size.required_complexity(tier);

    for _ in 0..max_attempts {
        let mut solver = Solver::from_board(size, vec![0; cells]);
        if !solver.fill_random() {
            continue;
        }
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

        if removed != target {
            continue;
        }
        let clues = solver.board;
        if min_complexity > 0 && Solver::naked_singles_remaining(size, &clues) < min_complexity {
            continue;
        }
        if validate_puzzle(size, tier, &clues, &solution).is_ok() {
            return Ok(Puzzle {
                size,
                clues,
                solution,
            });
        }
    }

    Err(GenerationError::AttemptsExhausted {
        size,
        tier,
        attempts: max_attempts,
    })
}

pub fn generate(size: Size, tier: u8) -> Puzzle {
    try_generate(size, tier).expect("sudoku generator produces a board")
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
                    assert_eq!(
                        nontrivial, runs,
                        "expected every hard {:?} puzzle to require more than naked singles",
                        size
                    );
                }
            }
        }
    }

    #[test]
    fn invalid_tiers_and_exhausted_attempts_fail_without_serving_easier_boards() {
        for bad_tier in [0, 5, 7, 9, 11] {
            assert_eq!(
                try_generate(Size::Mini, bad_tier).err(),
                Some(GenerationError::InvalidTier(bad_tier))
            );
            assert_eq!(
                try_generate(Size::Medium, bad_tier).err(),
                Some(GenerationError::InvalidTier(bad_tier))
            );
            assert_eq!(
                try_generate(Size::Classic, bad_tier).err(),
                Some(GenerationError::InvalidTier(bad_tier))
            );
        }
        assert_eq!(
            try_generate_with_limit(Size::Classic, 10, 0).err(),
            Some(GenerationError::AttemptsExhausted {
                size: Size::Classic,
                tier: 10,
                attempts: 0,
            })
        );
        // A valid puzzle with one extra filled clue (easier than target) must fail validation.
        let mut p = try_generate(Size::Mini, 8).unwrap();
        let blank_idx = p.clues.iter().position(|&v| v == 0).unwrap();
        p.clues[blank_idx] = p.solution[blank_idx];
        assert!(validate_puzzle(Size::Mini, 8, &p.clues, &p.solution).is_err());
    }
}
