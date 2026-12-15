pub fn free_shipping(subtotal_cents: u64, express: bool) -> bool {
    if express { false } else { 5000 <= subtotal_cents }
}

fn base_price(grams: u64) -> u64 {
    if grams <= 1000 { 395 } else { if grams <= 5000 { 595 } else { 995 } }
}

pub fn quote(grams: u64, subtotal_cents: u64, express: bool) -> u64 {
    if free_shipping(subtotal_cents, express) {
        0
    } else {
        let surcharge = if express { 500 } else { 0 };
        base_price(grams) + surcharge
    }
}
