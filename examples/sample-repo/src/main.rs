use crate::api::routes;
use crate::domain::order::Order;

fn main() {
    routes::serve(Order::new(1));
}
