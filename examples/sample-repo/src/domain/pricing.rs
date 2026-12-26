pub struct Money {
    cents: i64,
}

impl Money {
    pub fn zero() -> Money {
        Money { cents: 0 }
    }
}
