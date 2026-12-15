from dataclasses import dataclass
import pricing


@dataclass(frozen=True)
class Receipt:
    order_id: str
    delivery: str
    shipping_cents: int
    total_cents: int


def free_shipping(subtotal_cents: int, express: bool) -> bool:
    return pricing.free_shipping(subtotal_cents, express)


def quote(grams: int, subtotal_cents: int, express: bool) -> int:
    return pricing.quote(grams, subtotal_cents, express)


def delivery(method: str) -> str:
    return "Next day" if method == "express" else "3–5 days"


def checkout(order_id: str, grams: int, subtotal_cents: int, method: str) -> Receipt:
    cost = quote(grams, subtotal_cents, method == "express")
    return Receipt(
        order_id=order_id,
        delivery=delivery(method),
        shipping_cents=cost,
        total_cents=subtotal_cents + cost,
    )


def verify_checkout() -> bool:
    return checkout("Köln-42", 1001, 5000, "express").total_cents == 6095


def verify_free() -> bool:
    return quote(30000, 5000, False) == 0


def verify_express() -> bool:
    return quote(1001, 5000, True) == 1095


def verify_standard() -> bool:
    return quote(1000, 4999, False) == 395


if __name__ == "__main__":
    print(quote(1001, 5000, True))
