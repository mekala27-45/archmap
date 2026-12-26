use crate::model::ScanConfig;
use crate::scan::{from_files, ScanResult};

/// A planted multi language shop codebase. It carries one dependency
/// cycle, two layer violations, two orphans, one isolated module, and
/// five external dependencies, so the demo and the evaluation gates
/// can assert exact numbers instead of vague shapes.
pub fn planted() -> ScanResult {
    let files: Vec<(String, String)> = vec![
        (
            "src/main.rs".into(),
            "use crate::api::routes;\nuse crate::domain::order::Order;\n\nfn main() {\n    let order = Order::new(1);\n    routes::serve(order);\n}\n".into(),
        ),
        (
            "src/api/routes.rs".into(),
            "use crate::application::checkout;\nuse crate::domain::order::Order;\n\npub fn serve(order: Order) {\n    checkout::run(order);\n}\n".into(),
        ),
        (
            "src/application/checkout.rs".into(),
            "use crate::application::notify;\nuse crate::domain::order::Order;\nuse crate::domain::pricing;\nuse crate::domain::repository::OrderRepository;\nuse std::collections::HashMap;\n\npub struct Checkout;\n\npub fn run(order: Order) {\n    let _totals: HashMap<u64, pricing::Money> = HashMap::new();\n    notify::send(order.id());\n}\n\nfn audit(_repo: &dyn OrderRepository) {}\n".into(),
        ),
        (
            "src/application/notify.rs".into(),
            "use crate::application::checkout::Checkout;\n\npub fn send(order_id: u64) {\n    let _ = Checkout;\n    println!(\"order {order_id} confirmed\");\n}\n".into(),
        ),
        (
            "src/domain/order.rs".into(),
            "use crate::domain::pricing::Money;\n\npub struct Order {\n    id: u64,\n    total: Money,\n}\n\nimpl Order {\n    pub fn new(id: u64) -> Order {\n        Order { id, total: Money::zero() }\n    }\n    pub fn id(&self) -> u64 {\n        self.id\n    }\n}\n".into(),
        ),
        (
            "src/domain/pricing.rs".into(),
            "pub struct Money {\n    cents: i64,\n}\n\nimpl Money {\n    pub fn zero() -> Money {\n        Money { cents: 0 }\n    }\n}\n".into(),
        ),
        (
            "src/domain/repository.rs".into(),
            "use crate::domain::order::Order;\n\npub trait OrderRepository {\n    fn save(&self, order: &Order);\n}\n".into(),
        ),
        (
            "src/domain/report.rs".into(),
            "use crate::infrastructure::db::Db;\n\npub fn daily(db: &Db) -> usize {\n    db.count_orders()\n}\n".into(),
        ),
        (
            "src/infrastructure/db.rs".into(),
            "use crate::domain::order::Order;\nuse serde::Serialize;\n\n#[derive(Serialize)]\npub struct Db;\n\nimpl Db {\n    pub fn count_orders(&self) -> usize {\n        0\n    }\n    pub fn save(&self, _order: &Order) {}\n}\n".into(),
        ),
        (
            "src/legacy/orphan.rs".into(),
            "pub fn unused_helper() -> u64 {\n    42\n}\n".into(),
        ),
        (
            "cmd/server/main.go".into(),
            "package main\n\nimport (\n    \"fmt\"\n\n    \"example.com/shop/internal/orders\"\n)\n\nfunc main() {\n    fmt.Println(orders.Total())\n}\n".into(),
        ),
        (
            "internal/orders/orders.go".into(),
            "package orders\n\nimport \"example.com/shop/internal/pricing\"\n\nfunc Total() int {\n    return pricing.Cents()\n}\n".into(),
        ),
        (
            "internal/pricing/pricing.go".into(),
            "package pricing\n\nfunc Cents() int {\n    return 1299\n}\n".into(),
        ),
        (
            "app/main.py".into(),
            "from domain.invoice import Invoice\nfrom services.billing import charge\n\n\ndef run():\n    invoice = Invoice(1)\n    charge(invoice)\n\n\nif __name__ == \"__main__\":\n    run()\n".into(),
        ),
        (
            "services/billing.py".into(),
            "import requests\n\nfrom domain.invoice import Invoice\n\n\ndef charge(invoice: Invoice):\n    return requests.post(\"https://payments.example.com\", json={\"id\": invoice.id})\n".into(),
        ),
        (
            "domain/invoice.py".into(),
            "class Invoice:\n    def __init__(self, invoice_id):\n        self.id = invoice_id\n".into(),
        ),
        (
            "web/index.ts".into(),
            "import React from 'react';\nimport { renderPage } from './ui/page';\n\nexport function boot() {\n  return React.createElement(renderPage);\n}\n".into(),
        ),
        (
            "web/ui/page.tsx".into(),
            "import { fetchCart } from '../services/cartService';\n\nexport function renderPage() {\n  return fetchCart();\n}\n".into(),
        ),
        (
            "web/services/cartService.ts".into(),
            "import { Cart } from '../domain/cart';\n\nexport function fetchCart(): Cart {\n  return new Cart();\n}\n".into(),
        ),
        (
            "web/domain/cart.ts".into(),
            "export class Cart {\n  items: string[] = [];\n}\n".into(),
        ),
        (
            "web/domain/legacy.ts".into(),
            "import { load } from '../infrastructure/storage';\n\nexport function legacyCart() {\n  return load('cart');\n}\n".into(),
        ),
        (
            "web/infrastructure/storage.ts".into(),
            "export function load(key: string): string {\n  return key;\n}\n".into(),
        ),
    ];
    from_files(
        files,
        Some("example.com/shop".to_string()),
        &ScanConfig::default(),
    )
    .expect("planted sample must scan cleanly")
}
