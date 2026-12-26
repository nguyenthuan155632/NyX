"""The suite that Browser Swarm is measured with: sixteen tests of the shop in
tools/swarmshop, which need nothing of each other.

There are eight kinds, each twice, with other accounts and items. Each test has a
namespace of its own at the shop, so its accounts, carts and orders are its own. One of
them finds a mistake each time: `double-order-1` is in a shop that takes an order twice.
All others pass. What is expected follows from the seed.

`tests(seed)` has them in the order they are to ask for their turn, and `counted` says of
the results of a run whether they are what they should be. Each knows what to tell
a helper (`goal`, `data`, `asserts`), and `plays` does it with `nyx web`, as an agent
would by the brief of skills/nyx-web/swarm.md, without one.

    python3 scripts/swarm/suite.py [SEED]     prints them
"""
import os
import sys
from dataclasses import dataclass, field
from typing import Callable

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tools", "swarmshop"))
sys.dont_write_bytecode = True
import server as shop  # noqa: E402

VERSION = "shop-bench-v1"
SEED = 47
MISTAKE = "double-order-1"


@dataclass
class Test:
    name: str
    goal: str
    data: dict
    # What it is to report: name, what it means, and the text that is to be there.
    asserts: list
    plays: Callable
    viewport: str = ""
    # What the shop is to be like, for its `reset`.
    shop: dict = field(default_factory=dict)

    @property
    def outcome(self):
        return "failed" if self.name == MISTAKE else "passed"

    @property
    def holds(self):
        """{assertion: whether it is to hold}"""
        return {id: self.name != MISTAKE for id, _, _ in self.asserts}


def user(name):
    return {"user": name, "access-code": shop.code_of(name)}


def sign_in(page, code=None):
    page.open("login")
    page.type("User", page.data["user"])
    page.type("Access code", code or page.data["access-code"])
    page.click("Sign in", "Wrong user or access code" if code else "Account of")


def signs_in(page):
    sign_in(page)
    page.step("Signed in")
    page.claims("account")
    page.open("orders")
    page.claims("no-orders")


def refused(page):
    sign_in(page, "not-the-code")
    page.step("Tried a wrong access code")
    page.claims("refused")
    page.type("Access code", page.data["access-code"])
    page.click("Sign in", "Account of")
    page.step("Signed in with the right one")
    page.claims("account")


def finds_item(page):
    page.open("")
    page.type("Search", page.data["sku"], "1 of 24 items")
    page.step("Searched for the item")
    page.claims("found")
    page.click("Clear", "24 of 24 items")
    page.step("Cleared the search")
    page.claims("full-list")


def finds_kind(page):
    page.open("")
    page.type("Search", page.data["kind"], page.expected["count"])
    page.step("Searched for the kind")
    page.claims("count")
    page.type("Search", "nothing like it", "0 of 24 items")
    page.step("Searched for what is not there")
    page.claims("none")


def adds_up(page):
    sign_in(page)
    page.open("cart")
    page.step("Opened the cart")
    page.claims("total")
    page.click("Checkout", "items for")
    page.step("Pressed Checkout")
    page.claims("items")


def narrow(page):
    sign_in(page)
    page.open("cart")
    page.web("scroll", "bottom")
    page.step("Scrolled the cart to its end")
    page.claims("narrow")
    page.click("Checkout", "items for")
    page.step("Pressed Checkout")
    page.claims("reachable")


def orders_twice(page):
    sign_in(page)
    for id in ("first", "second"):
        page.open("checkout")
        page.click("Place order", "Order placed")
        page.step(f"Placed the {id} order")
        page.open("orders")
        page.claims(id)


def double(page):
    sign_in(page)
    page.open("checkout")
    page.click("Place order", "Order placed", "--double")
    page.step("Clicked Place order twice before the first reply")
    page.open("orders")
    page.claims("single-order")


def tests(seed=SEED):
    has = shop.Space("any", seed)
    named = {item["sku"]: item["name"] for item in has.catalog}
    many = lambda kind: sum(kind in item["name"] for item in has.catalog)
    total = lambda name: sum(has.catalog[n]["price"] for n in has.carts[name])
    double_goal = "Sign in at login, open checkout, and click Place order twice before the first answer, with one command: click REF --double. Then see at orders how many orders there are. Do not order again."

    def twice(name, goal, plays, *each, **more):
        for n, (data, asserts) in enumerate(each, 1):
            yield Test(f"{name}-{n}", goal, data, asserts, plays, **more)

    kinds = [
        list(twice("sign-in", "Sign in at login. See whose account it is, then see at orders that there are none yet.", signs_in, *(
            (user(who), [("account", "The page names the account", f"Account of {who}"), ("no-orders", "The orders page counts no order", "order_count = 0")])
            for who in ("ada", "linus")))),
        list(twice("refused", "Try to sign in at login with the access code not-the-code. It has to be refused. Then sign in with the right one.", refused, *(
            (user(who), [("refused", "The page says that the access code is wrong", "Wrong user or access code"), ("account", "The page names the account then", f"Account of {who}")])
            for who in ("grace", "margaret")))),
        list(twice("item", "Search the list of the shop for the sku. Then press Clear.", finds_item, *(
            ({"sku": sku}, [("found", "The item is listed by its name", named[sku]), ("full-list", "All are listed again", "24 of 24 items")])
            for sku in ("SKU-107", "SKU-118")))),
        list(twice("kind", "Search the list of the shop for the kind, and see how many there are. Then search for: nothing like it", finds_kind, *(
            ({"kind": kind}, [("count", "All of that kind are counted", f"{many(kind)} of 24 items"), ("none", "Nothing is found the second time", "0 of 24 items")])
            for kind in ("Lamp", "Chair")))),
        list(twice("cart", "Sign in at login, open cart and see its total. Then press Checkout.", adds_up, *(
            (user(who), [("total", "The cart has the right total", f"Total {total(who)} €"), ("items", "The checkout has all items", f"{shop.IN_CART} items for {who}")])
            for who in ("linus", "ada")))),
        list(twice("narrow", "Sign in at login, open cart, scroll to its end and press Checkout there. The page is as narrow as on a phone.", narrow, *(
            (user(who), [("narrow", "The page says how large it is", "page 390 x 844 px"), ("reachable", "Checkout can be pressed, and opens the checkout", f"{shop.IN_CART} items for {who}")])
            for who in ("margaret", "grace")), viewport="390x844")),
        list(twice("orders", "Sign in at login, open checkout and place an order. See at orders how many there are. Then do it once more.", orders_twice, *(
            (user(who), [("first", "There is one order", "order_count = 1"), ("second", "Then there are two", "order_count = 2")])
            for who in ("ada", "linus")))),
        list(twice("double-order", double_goal, double, *(
            (user(who), [("single-order", "Two clicks make one order", "order_count = 1")])
            for who in ("grace", "margaret")))),
    ]
    all = [of[n] for n in (0, 1) for of in kinds]
    for test in all:
        test.shop = {"double": "1"} if test.name == MISTAKE else {}
    return all


def at_once(rows):
    """The most tests that had a page at one time, and for how many ms at least two had."""
    ran = [(row["started_ms"], row["ended_ms"]) for row in rows if row["started_ms"] is not None and row["ended_ms"] is not None]
    most = max((sum(a <= t < b for a, b in ran) for t, _ in ran), default=0)
    ends, total, on, last = sorted([(a, 1) for a, _ in ran] + [(b, -1) for _, b in ran]), 0, 0, 0
    for at, change in ends:
        total += (at - last) if on > 1 else 0
        on, last = on + change, at
    return most, total


def counted(rows, tests):
    """What came of it, and where that is not what the suite says."""
    by = {test.name: test for test in tests}
    differs = [f"{test.name} has no result" for test in tests if not any(row["task"] == test.name for row in rows)]
    held = [a for row in rows for a in row["assertions"]]
    for row in rows:
        test = by[row["task"]]
        if row["outcome"] != test.outcome:
            differs.append(f"{test.name} {row['outcome']}")
        if {a["id"]: a["passed"] for a in row["assertions"]} != test.holds:
            differs.append(f"{test.name}: {[(a['id'], a['actual']) for a in row['assertions']]}, missing {row['missing']}")
    outcomes = [row["outcome"] for row in rows]
    return {
        "passed": outcomes.count("passed"), "failed": outcomes.count("failed"), "incomplete": len(tests) - outcomes.count("passed") - outcomes.count("failed"),
        "assertions": [sum(a["passed"] for a in held), sum(not a["passed"] for a in held), sum(len(row["missing"]) for row in rows)],
        "found": sorted([row["task"], row["outcome"], [[a["id"], a["actual"]] for a in row["assertions"]]] for row in rows),
        "differs": differs,
    }


if __name__ == "__main__":
    seed = int(sys.argv[1]) if len(sys.argv) > 1 else SEED
    print(f"{VERSION}, seed {seed}")
    for test in tests(seed):
        print(f"{test.name:16} {test.outcome:7} {', '.join(f'{id}: {text}' for id, _, text in test.asserts)}")
