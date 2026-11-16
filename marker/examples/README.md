# Example inputs for the command line

Invented example data to try the batch commands without your own files.

| File | What it is |
|---|---|
| `cutorder.json` | A cut order: 120 Simon shirts (S 20, M 40, L 40, XL 20) on 150 cm fabric. The pattern is the MIT-licensed FreeSewing Simon in `testdata/open/freesewing/`. |
| `rolls.json` | A roll register: twelve inspected rolls of one 150 cm fabric, one lot, two shade groups. |

From the `marker` folder:

```sh
# Plan lays (size ratios and plies) for the order.
cargo run --release -p beta-marker-cli -- plan examples/cutorder.json --time-per-marker 5 -o plan.json
# The whole run: rolls, plan, final markers, spreading, bundles and files.
cargo run --release -p beta-marker-cli -- pipeline examples/cutorder.json --rolls examples/rolls.json --time-per-marker 2 --final-time 20 -o cutting-room
```

`beta-marker cutroom` reads the lays and bundles that `pipeline` writes. Times are search seconds; longer searches give
shorter markers.

The `pipeline` spreading plan may carry the rest of one roll into the next lay (for example 4 passes of a roll in the
first lay and 3 in the second). The app's Cutting floor keeps an opened roll for one lay: the rest of the roll comes back
to stock as an end, and the next lay takes it from there. A factory that plans with the command line and spreads with the
app gets the same lays and garments, but the floor's roll list for each lay can differ from `spreading-plan.csv`. The other files in this folder (`*.rs`, `jobs/`) are benchmark helpers for developers.
