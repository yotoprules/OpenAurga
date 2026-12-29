use super::{End, Found};
use openaurga_client::manage::Pieces;
use std::time::Duration;

const NONE: &str = "Bluetooth isn't supported on this system.";

pub fn search(_: &End, _: &mut dyn FnMut(Vec<Found>)) -> Result<(), String> {
    Err(NONE.into())
}

pub struct Connection;

impl Connection {
    pub fn open(_: &str) -> Result<Self, String> {
        Err(NONE.into())
    }
}

impl Pieces for Connection {
    fn write(&mut self, _: &[u8]) -> Result<(), String> {
        Err(NONE.into())
    }

    fn next(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        Err(NONE.into())
    }
}
