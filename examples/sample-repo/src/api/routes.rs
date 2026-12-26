use crate::application::checkout;
use crate::domain::order::Order;

pub fn serve(order: Order) {
    checkout::run(order);
}
