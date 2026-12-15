mod pricing;

struct Receipt<'a> {
    order_id: &'a str,
    delivery: &'a str,
    shipping_cents: u64,
    total_cents: u64,
}

fn free_shipping(subtotal_cents: u64, express: bool) -> bool {
    pricing::free_shipping(subtotal_cents, express)
}

fn quote(grams: u64, subtotal_cents: u64, express: bool) -> u64 {
    pricing::quote(grams, subtotal_cents, express)
}

fn delivery(method: &str) -> &'static str {
    if method == "express" { "Next day" } else { "3–5 days" }
}

fn checkout<'a>(order_id: &'a str, grams: u64, subtotal_cents: u64, method: &str) -> Receipt<'a> {
    let cost = quote(grams, subtotal_cents, method == "express");
    Receipt {
        order_id,
        delivery: delivery(method),
        shipping_cents: cost,
        total_cents: subtotal_cents + cost,
    }
}

fn verify_checkout() -> bool {
    checkout("Köln-42", 1001, 5000, "express").total_cents == 6095
}

fn verify_free() -> bool {
    quote(30000, 5000, false) == 0
}

fn verify_express() -> bool {
    quote(1001, 5000, true) == 1095
}

fn verify_standard() -> bool {
    quote(1000, 4999, false) == 395
}

fn main() {
    println!("{}", quote(1001, 5000, true))
}
