use crate::domain::pricing::Money;

pub struct Order {
    id: u64,
}

impl Order {
    pub fn new(id: u64) -> Order {
        Order { id }
    }

    pub fn total(&self) -> Money {
        Money::zero()
    }
}
