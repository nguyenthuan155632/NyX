# swarmshop

A small shop to test browser helpers with: `scripts/swarm-check.sh`,
`scripts/swarm-agents.sh`, `scripts/swarm-bench.sh`, `scripts/swarm-review-demo.sh`
and the examples of the skill use it.
It needs Python 3 and nothing else, and answers this machine only.

```sh
python3 tools/swarmshop/server.py                 # prints its address
python3 tools/swarmshop/server.py 8791 --log hits # on that port, each request a line of JSON in hits
python3 tools/swarmshop/server.py --build shop-1  # every page says build shop-1
```

The first part of a path is a namespace, such as `/checkout/cart`. Each has
accounts, carts and orders of its own, and is there once it is asked for. Give
each task its own, so that none depends on what another one did.

`/NAMESPACE/reset` makes it new, and says what it is now:

| Option | |
| --- | --- |
| `seed=N` | the catalog and the carts, the same for the same N (default: 47) |
| `double=1` | the mistake to find: each click on Place order makes an order |
| `layout=broken` | the other one: the Checkout button is cut off in a narrow page |
| `delay=MS` | each answer comes so late. `?delay=MS` with a page is for that page only |

`/NAMESPACE/slow?delay=MS` changes only that, and keeps the rest.

The users are `ada`, `grace`, `linus` and `margaret`, each with the access code
`NAME-code`. All pages are on one origin, and who is signed in is one cookie for
all namespaces. Each page says that and how large it is, in its own px.

| Page | What there is |
| --- | --- |
| `/NAMESPACE/` | the catalog, 24 items from SKU-100 on, with a search and a button that clears it |
| `/NAMESPACE/login` | sign in; it is sent by a script. `?form=1` is a plain form with a password |
| `/NAMESPACE/account` | who is signed in |
| `/NAMESPACE/cart` | 12 items, and the Checkout button below them |
| `/NAMESPACE/checkout` | Place order. Two clicks before the first answer make one order, unless `double=1` |
| `/NAMESPACE/orders` | `order_count = N` |

`/NAMESPACE/api/me`, `api/orders` and `api/search?q=TEXT` answer the same in
JSON, and `api/build` says which build is served: the one of `--build`, or null.
