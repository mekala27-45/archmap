use crate::domain::order::Order;
use crate::domain::pricing::Money;

pub fn run(order: Order) -> Money {
    order.total()
}
