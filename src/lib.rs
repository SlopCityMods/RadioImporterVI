pub mod audio;
pub mod games;
pub mod hash;
pub mod install;
pub mod iv;
pub mod logo;
pub mod sa;
pub mod setup;
pub mod txd;
pub mod v;

/// The parts of a show the person can leave out.
#[derive(Clone, Copy)]
pub struct Options {
    pub dj: bool,
    pub adverts: bool,
}

/// One line of the song list: when it starts, what it is.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Song {
    pub at: f64,
    pub title: String,
    pub artist: String,
}

/// Told how far a job is (0..1); answers false to stop it.
pub type Progress<'a> = &'a mut dyn FnMut(f32) -> bool;

/// Small repeatable shuffler: the same station always gets the same order.
pub struct Dice(pub u64);
impl Dice {
    pub fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.next(i + 1));
        }
    }
}
