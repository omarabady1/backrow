//! Kotlin asks for pictures itself and keeps them decoded, so there's nothing to do for it here.

use crate::addons::Addons;
use crate::shell::Waker;
use std::sync::Arc;

pub type Arrived = ();

pub struct Pictures;

impl Pictures {
    pub fn new(
        _: &Arc<Addons>,
        _: Waker,
        _: impl Fn(Arrived) + Clone + Send + 'static,
    ) -> Pictures {
        Pictures
    }

    pub fn any_new(&self) -> bool {
        false
    }

    pub fn arrived(&self, (): Arrived, _: f32) {}
}
