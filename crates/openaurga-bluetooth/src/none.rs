use openaurga_text::{mark, t};
use super::{End, Found};
use openaurga_client::manage::Pieces;
use std::time::Duration;

const NONE: &str = mark("Bluetooth isn't supported on this system.");

pub fn search(_: &End, _: &mut dyn FnMut(Vec<Found>)) -> Result<(), String> {
    Err(t(NONE).into())
}

pub struct Connection;

impl Connection {
    pub fn open(_: &str) -> Result<Self, String> {
        Err(t(NONE).into())
    }
}

impl Pieces for Connection {
    fn write(&mut self, _: &[u8]) -> Result<(), String> {
        Err(t(NONE).into())
    }

    fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        Err(t(NONE).into())
    }
}
