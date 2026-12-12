mod ui;
use range::session::{Session, directory};
use serde_json::Value;
use std::{
    fs,
    io::{self, IsTerminal},
    path::PathBuf,
};

/// A coach can discuss a decision blind, without the player's choice, the
/// later runout or the result. No access to the live session is needed.
fn spot(hand: &Value, index: usize) -> io::Result<Value> {
    let mut previous = Vec::new();
    let mut decision = 0;
    for e in hand["decisions"].as_array().into_iter().flatten() {
        if e["actor"] == "you" {
            decision += 1;
            if decision == index {
                return Ok(serde_json::json!({
                    "hand":hand["hand"],"decision":index,"button":hand["button"],
                    "hole_cards":hand["your_cards"],"blinds_bb":hand["blinds_bb"],
                    "starting_bb":hand["starting_bb"],"prior_actions":previous,
                    "street":e["street"],"board":e["board"],
                    "pot_bb":e["pot_before_bb"],"to_call_bb":e["to_call_bb"],
                    "you_behind_bb":e["you_behind_bb"],"ai_behind_bb":e["ai_behind_bb"],
                    "min_to_bb":e["min_to_bb"],"max_to_bb":e["max_to_bb"]
                }));
            }
        }
        previous.push(
            serde_json::json!({"street":e["street"],"actor":e["actor"],"action":e["action"]}),
        );
    }
    Err(io::Error::other(format!(
        "This hand has {decision} player decisions. Start at 1."
    )))
}

fn review(which: Option<&str>, blind: Option<usize>) -> io::Result<()> {
    let dir = directory().join("hands");
    let mut files = vec![];
    if dir.is_dir() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "json") {
                files.push(path)
            }
        }
    }
    files.sort();
    if files.is_empty() {
        println!("Finish a hand in range to start your history.");
        return Ok(());
    }
    let get =
        |path: &PathBuf| -> io::Result<Value> { Ok(serde_json::from_slice(&fs::read(path)?)?) };
    match which {
        Some("list" | "marked") => {
            let mut count = 0;
            for path in files.iter().rev() {
                let hand = get(path)?;
                let marked = hand["marked"] == true;
                if which == Some("marked") && !marked {
                    continue;
                }
                let outcome = &hand["outcome"];
                println!(
                    "{} #{:03}  {}    {:<15} {:+} bb",
                    if marked { "*" } else { " " },
                    hand["hand"].as_u64().unwrap_or_default(),
                    hand["your_cards"].as_str().unwrap_or_default(),
                    outcome["board"].as_str().unwrap_or_default(),
                    outcome["your_net_bb"].as_f64().unwrap_or_default()
                );
                count += 1;
                if count == 30 {
                    break;
                }
            }
            if count == 0 {
                println!("Press M in a hand to mark it.")
            }
        }
        other => {
            let file = match other {
                Some(n) => dir.join(format!(
                    "{:08}.json",
                    n.parse::<u64>().map_err(|_| io::Error::other(
                        "Use range review [number | list | marked]"
                    ))?
                )),
                None => files.pop().unwrap(),
            };
            if !file.exists() {
                return Err(io::Error::other("No completed hand with that number"));
            }
            let mut hand = get(&file)?;
            if let Some(index) = blind {
                println!("{}", serde_json::to_string_pretty(&spot(&hand, index)?)?);
                return Ok(());
            }
            let outcome = hand["outcome"].take();
            println!(
                "Review hand #{} one decision at a time. Use only the board and actions known at that point. Ask me to estimate the AI's range before giving feedback. Compare alternatives in big blinds, separate assumptions from facts, and judge decisions independently of the result.\n",
                hand["hand"]
            );
            println!(
                "Button {}   You {}   Stacks {}   Blinds 0.5 / 1 bb",
                hand["button"], hand["your_cards"], hand["starting_bb"]
            );
            for d in hand["decisions"].as_array().into_iter().flatten() {
                let s = |key: &str| d[key].as_str().unwrap_or_default();
                print!(
                    "\n{}  {}  | pot {} bb, call {} bb",
                    s("street"),
                    s("board"),
                    d["pot_before_bb"],
                    d["to_call_bb"]
                );
                if !d["min_to_bb"].is_null() {
                    print!(", bet/raise to {}–{}", d["min_to_bb"], d["max_to_bb"])
                }
                if let Some(x) = d["call_break_even_pct_no_future_betting"].as_f64() {
                    print!(" | {:.1}% if betting ends", x)
                }
                println!("\n  {} {}", s("actor"), s("action"));
            }
            println!(
                "\nResult (read last)\n{}\n\n{}",
                serde_json::to_string_pretty(&outcome)?,
                file.display()
            );
        }
    }
    Ok(())
}
fn run() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let arg = args.next();
    match arg.as_deref() {
        Some("review") => review(args.next().as_deref(), None),
        Some("spot") => {
            let hand = args.next();
            let index = args
                .next()
                .unwrap_or_else(|| "1".into())
                .parse::<usize>()
                .map_err(|_| io::Error::other("Use range spot HAND DECISION"))?;
            review(hand.as_deref(), Some(index))
        }
        Some("logs") => {
            println!("{}", directory().join("hands").display());
            Ok(())
        }
        Some("-h" | "--help" | "help") => {
            println!(
                "range                 Play or resume heads-up Hold'em\nrange --fast          Skip transition delays\nrange review          Review your latest completed hand\nrange review 18       Review a hand by number\nrange review list     Recent hands\nrange review marked   Recent bookmarks\nrange spot 18 2       Second decision without spoilers\nrange logs            Local folder for agent review\n\nIn game, use ? for help and Q to save and quit."
            );
            Ok(())
        }
        None | Some("--fast" | "--hu") => {
            if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
                return Err(io::Error::other("Open a terminal and type range to play."));
            }
            ui::play(
                Session::open(directory())?,
                arg.as_deref() == Some("--fast"),
            )
        }
        _ => Err(io::Error::other("Unknown option. Try range --help")),
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("range: {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blind_review_does_not_leak_later_actions_or_cards() {
        let h = serde_json::json!({"hand":18,"your_cards":"K♣ Q♠",
            "decisions":[{"actor":"you","action":"call"},{"actor":"ai","action":"checks"},
            {"actor":"you","action":"bet 9","board":"K♠ 9♥ 6♥","added_bb":9},
            {"actor":"ai","action":"folds"}],"outcome":{"board":"K♠ 9♥ 6♥ 2♦ 5♦"}});
        let data = spot(&h, 2).unwrap();
        assert_eq!(data["prior_actions"].as_array().unwrap().len(), 2);
        for hidden in ["bet 9", "folds", "2♦", "outcome", "added_bb"] {
            assert!(!data.to_string().contains(hidden));
        }
        assert!(spot(&h, 3).is_err());
    }
}
