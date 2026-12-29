//! Where a machine is on several workers ([`super::halves`] on x86-64): on no other
//! architecture is one, and this is all that the rest of the vmm asks of it there.

use kvm_ioctls::VcpuFd;

/// There is none of these.
pub enum Half {}

pub fn is_lost() -> bool {
    false
}

/// A worker lends processors to a machine of another on x86-64 alone.
pub mod far {
    use std::net::TcpListener;

    pub struct Guest {
        pub key: String,
        pub memory: u64,
        pub room: u64,
    }

    pub fn lend(_: &TcpListener, _: &Guest) -> anyhow::Result<()> {
        anyhow::bail!("only an x86-64 worker lends its processors to a machine of another")
    }
}

impl Half {
    pub fn sits(&self, _: usize) {
        match *self {}
    }

    pub fn is_out(&self, _: usize) -> bool {
        match *self {}
    }

    pub fn goes_in(&self, _: usize) {
        match *self {}
    }

    pub fn comes_out(&self, _: usize) {
        match *self {}
    }

    pub fn is_away(&self, _: usize) -> bool {
        match *self {}
    }

    pub fn said(&self, _: usize, _: u16, _: u8) {
        match *self {}
    }

    pub fn reads_again(&self, _: usize, _: bool, _: u64, _: &mut [u8]) -> bool {
        match *self {}
    }

    pub fn before_run(&self, _: usize, _: &mut VcpuFd) {
        match *self {}
    }
}
