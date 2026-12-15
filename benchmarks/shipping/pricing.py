def free_shipping(subtotal_cents: int, express: bool) -> bool:
    return False if express else 5000 <= subtotal_cents


def base_price(grams: int) -> int:
    return 395 if grams <= 1000 else (595 if grams <= 5000 else 995)


def quote(grams: int, subtotal_cents: int, express: bool) -> int:
    if free_shipping(subtotal_cents, express):
        return 0
    surcharge = 500 if express else 0
    return base_price(grams) + surcharge
