//! Outil de contrôle en ligne de commande : `cargo run --example cli -- <commande>`
use filon_lib::*;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| a.get(i).map(|s| s.as_str()).unwrap_or("");
    match arg(0) {
        "detecter" => println!("{}", serde_json::to_string_pretty(&hardware::detect()).unwrap()),
        "photo" => {
            let m = market::fetch(None);
            for (k, v) in &m.sources {
                eprintln!("{k}: {v}");
            }
            std::fs::write(arg(1), serde_json::to_string(&m).unwrap()).unwrap();
        }
        "classer" => {
            let m = if arg(3) == "" { market::fetch(None) } else { serde_json::from_str(&std::fs::read_to_string(arg(3)).unwrap()).unwrap() };
            let d = catalog::get().device(arg(1), arg(2)).expect("matériel inconnu");
            println!("BTC {:.0} $", m.btc_usd);
            for r in profit::rank(arg(1), d, &m, &store::load()) {
                println!(
                    "{:9} {:22} {:9.3e} {:4.0}W rev {:7.4} net {:7.4} conf {:3} {:8} vol {:9.0} pool {:?} min {:?} {}",
                    r.sym, r.algo, r.hr, r.watts, r.revenue, r.profit, r.trust, r.hr_kind, r.volume,
                    r.pool.as_ref().map(|p| (&p.p.name, p.most_used)), r.payout_days.map(|d| d.round()), r.sources.join("/")
                );
            }
            for (k, s) in &m.storage {
                println!("{k}: {:.6} $/To/jour, réseau {:.0} To", s.usd_tb_day, s.network_tb);
            }
        }
        "mesurer" => {
            let list = match arg(2) {
                "tout" => mining::benchable(arg(1), &mining::gpu_vendor(&store::load())),
                x => x.split(',').map(String::from).collect(),
            };
            mining::bench_start(list.into_iter().map(|x| (arg(1).to_string(), x)).collect(), arg(3).parse().unwrap_or(15)).unwrap();
            let mut n = 0;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let b = mining::bench_state();
                for r in &b.results[n..] {
                    println!("{} {} {:.4e} {:.0}W {}", r.algo, r.miner, r.hr, r.watts, r.error.clone().unwrap_or_default());
                }
                n = b.results.len();
                if !b.running {
                    break;
                }
            }
        }
        "maj" => println!("{}", serde_json::to_string_pretty(&install::update_all()).unwrap()),
        "verifier" => println!("{:?}", install::verified_exe(catalog::get().miner(arg(1)).expect("mineur inconnu"))),
        _ => eprintln!("detecter | photo <fichier> | classer <gpu|cpu> <id> [photo] | mesurer <gpu|cpu> <algos|tout> [s] | maj | verifier <mineur>"),
    }
}
