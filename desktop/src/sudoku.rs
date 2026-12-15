//! Mini Sudoku. Generate on demand and stop counting at the second solution.
pub type Board = [u8; 16];

pub struct Puzzle {
    pub clues: Board,
    pub solution: Board,
}

fn solutions(board: &mut Board) -> u8 {
    let Some(i) = board.iter().position(|&n| n == 0) else {
        return 1;
    };
    let mut count = 0;
    for digit in 1..=4 {
        if (0..16).any(|j| {
            board[j] == digit
                && (j / 4 == i / 4 || j % 4 == i % 4 || (j / 8 == i / 8 && j % 4 / 2 == i % 4 / 2))
        }) {
            continue;
        }
        board[i] = digit;
        count += solutions(board);
        board[i] = 0;
        if count >= 2 {
            break;
        }
    }
    count
}

fn axis() -> [usize; 4] {
    let mut a = [0, 1, 2, 3];
    if fastrand::bool() {
        a.rotate_left(2);
    }
    if fastrand::bool() {
        a.swap(0, 1);
    }
    if fastrand::bool() {
        a.swap(2, 3);
    }
    a
}

pub fn generate(blanks: u8) -> Puzzle {
    let mut digits = [1, 2, 3, 4];
    fastrand::shuffle(&mut digits);
    let rows = axis();
    let cols = axis();
    let transpose = fastrand::bool();
    let solution: Board = std::array::from_fn(|i| {
        let (r, c) = if transpose {
            (i % 4, i / 4)
        } else {
            (i / 4, i % 4)
        };
        digits[([0, 2, 1, 3][rows[r]] + cols[c]) % 4]
    });
    let mut clues = solution;
    let mut order: [usize; 16] = std::array::from_fn(|i| i);
    fastrand::shuffle(&mut order);
    let mut removed = 0;
    for i in order {
        clues[i] = 0;
        if solutions(&mut clues) == 1 {
            removed += 1;
            if removed == blanks {
                break;
            }
        } else {
            clues[i] = solution[i];
        }
    }
    Puzzle { clues, solution }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boards_are_unique_and_valid() {
        for holes in [6, 8, 10] {
            for _ in 0..200 {
                let Puzzle {
                    mut clues,
                    solution,
                } = generate(holes);
                assert_eq!(clues.iter().filter(|&&n| n == 0).count(), holes as usize);
                assert_eq!(solutions(&mut clues), 1);
                for i in 0..16 {
                    assert!(clues[i] == 0 || clues[i] == solution[i]);
                }
                for n in 0..4 {
                    for mut cells in [
                        std::array::from_fn(|k| solution[4 * n + k]),
                        std::array::from_fn(|k| solution[n + 4 * k]),
                        std::array::from_fn(|k| {
                            solution[8 * (n / 2) + 2 * (n % 2) + 4 * (k / 2) + k % 2]
                        }),
                    ] {
                        cells.sort();
                        assert_eq!(cells, [1, 2, 3, 4]);
                    }
                }
            }
        }
    }
}
