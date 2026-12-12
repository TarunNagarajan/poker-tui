# Range

Play heads-up no-limit Texas Hold’em against one local opponent. A hand fits in a 45 × 11 terminal. The table stays quiet while you play. Afterward, step through your choices or give a coach a single decision with the outcome hidden.

```text
$ range

#018    river                      pot 30 bb
board   K♠  9♥  6♥  2♣  3♦
you     K♣  Q♠                         90 bb
ai ·    bets 10                        80 bb

› [f]old   [c]all 10   [r]aise  ▌

? help    h history    m mark    q quit
```

## Play

With Rust 1.89 or newer and Cargo on your PATH, run these commands from the checkout.

```sh
cargo install --locked --path .
range
```

Use a terminal with Unicode suits and true color. Start with `range --fast` to skip the brief pauses. All chips are virtual. No account, server, or API key is required.

Each player starts with 100 big blinds (bb). The dot marks the dealer, who posts 0.5 bb and acts first before the flop. The other player posts 1 bb and acts first on later streets. The flop reveals three cards, the turn one, and the river one. Make the best five-card hand from your two cards and the board. T means ten.

| Key | Action |
| --- | --- |
| C | Check for free or call the displayed price |
| F | Fold when facing a bet |
| B or R | Choose a bet or raise, then press Enter to commit |
| M | Mark or unmark the hand for later |
| H | Read the action history. Scroll with the arrow keys |
| ? | Show the basics. Press again for hand rankings |
| V | After a hand, review decisions with Left and Right |
| Enter | Deal the next hand after a result |
| T | Toggle transition delays |
| Esc | Cancel sizing or leave a panel |
| Q | Quit and resume here next time |

In the sizing line, type a total such as `2.5`, adjust by half a blind with the arrows, or press H for half pot, P for pot, or A for the maximum. The raise total includes your earlier contribution on this street. If you have posted 0.5 bb, raising to 2.5 bb costs another 2 bb. Pot presets calculate the raise after matching the current bet. The maximum is capped at what the other player can match.

Stacks carry over and the button alternates. When one stack reaches zero, the next hand starts a fresh match. Your history, cumulative result, and the opponent’s observations continue.

## Study one decision at a time

```sh
range review marked
range spot 18 2
range review 18
```

The first command lists your latest bookmarks. Substitute a completed hand number for 18. The second shows what you knew at your second decision, including earlier actions, the price and the legal raise limits. The last command prints the full sequence with the outcome at the end. Use `range review` for the last hand or `range review list` for recent hands.

Try asking a local agent to “Run `range spot 18 1`. Ask me which hands I think the AI could hold and what I would do. Wait for my answer before discussing alternatives. Advance one decision at a time. Only run `range review 18` after we finish.”

If the pot is 30 bb and calling costs 10 bb on the river, a call needs 10 / (30 + 10) = 25% equity to break even. On earlier streets this calculation assumes no further betting. For a pure bluff, the review shows the fraction of folds required if you always lose when called. Compare that hypothetical with how often your hand might actually win.

## Local history

`range logs` prints the directory containing one JSON file per completed hand. Each record includes your cards, the button, starting stacks, a chronological list of decisions, prices, available sizes, and a separate outcome. AI cards appear only at showdown. Marking a finished hand updates its record. Nothing is uploaded.

The default data location is `%LOCALAPPDATA%\Range` on Windows, or `$XDG_DATA_HOME/range` with a fallback to `~/.local/share/range` on Unix. The private `session.json` beside the history directory contains the live deal, including hidden cards, so point a coach only at the review commands or the `hands` directory. Set `RANGE_HOME` to a separate directory for an independent practice profile. Only one running game can own a profile.

## Opponent

The bot sees its two cards and the public board, stacks, and betting history. It weights possible hands using previous actions, bet sizes, draws, and hand strength. Recent patterns in your aggression, folds, and reraises influence its estimates. It samples runouts before and on the flop, enumerates the possible final cards on the turn, and compares sizes against a model of folding, calling and reraising.

On the river, it runs 48 iterations of alternating CFR+ over a reduced betting tree with all 1,081 possible private holdings per side before card conflicts. It removes incompatible holdings, splits ties, and samples from the averaged root strategy. The estimated ranges, limited bet sizes, two aggressive actions per search, and finite iterations make this a practice opponent with exploitable tendencies. Its decisions are not equilibrium answers.

## Development

```sh
cargo test --release --locked
cargo clippy --release --all-targets --locked -- -D warnings
cargo run --release --locked --example match -- 200
```

The last command deals 200 seeded hands per scripted opponent with fresh stacks and prints decision times and action frequencies. It runs independently of your session. These probes help detect behavioral regressions and do not establish playing strength against humans.

