//! Tries every operation against tests/mock_settings.py: `settings 127.0.0.1` or `settings bluetooth`.
//! Changes settings, so never run it with a real device.

use openaurga_bluetooth::{open, Search};
use openaurga_client::manage::*;
use std::sync::mpsc::channel;
use std::time::Duration;

fn main() {
    let way = std::env::args().nth(1).expect("an address or bluetooth");
    let mut to: Box<dyn Channel> = match way.parse() {
        Ok(ip) => Box::new(Direct(ip)),
        Err(_) => {
            let (tell, heard) = channel();
            let search = Search::start(move |r| drop(tell.send(r)));
            let list = heard.recv_timeout(Duration::from_secs(10)).expect("no answer").unwrap();
            assert!(list.len() == 1 && list[0].name == "Mock AURGA" && list[0].advert.id == "53ec4e71d0000000");
            drop(search);
            open(&list[0].address).unwrap()
        }
    };
    let mut code = "wrong1".to_string();
    let wrong = run(to.as_mut(), &mut code, &Op::Load);
    assert!(matches!(wrong, Err(Problem::Passcode)), "{:?}", wrong.err());
    code = "hunter22".into();
    let load = |to: &mut Box<dyn Channel>, code: &mut String| match run(to.as_mut(), code, &Op::Load) {
        Ok(Outcome::Info(i)) => i,
        Err(e) => panic!("{e:?}"),
        _ => panic!(),
    };
    let i = load(&mut to, &mut code);
    assert!(i.settings.name == "Mock AURGA" && i.settings.passcode == "hunter22" && i.settings.hotspot_password == "hotspot123");
    assert!(i.has_wake() && i.has_maintenance() && !i.on_network());

    // Without a restart, then with one.
    let after = Settings { passcode: "new code 1".into(), channel: 40, wake_mac: "00:11:22:33:44:55".into(), wake_port: 7, ..i.settings.clone() };
    let saved = run(to.as_mut(), &mut code, &Op::Save { before: i.settings, after: after.clone() });
    assert!(matches!(saved, Ok(Outcome::Info(i)) if i.settings == after) && code == "new code 1");
    let named = Settings { name: "Büro \"1\"".into(), ..after.clone() };
    assert!(run(to.as_mut(), &mut code, &Op::Save { before: after, after: named.clone() }) == Ok(Outcome::Away));
    assert!(load(&mut to, &mut code).settings == named);

    let Ok(Outcome::Networks(list)) = run(to.as_mut(), &mut code, &Op::Networks) else { panic!() };
    assert!(list.len() == 2 && list[0].name == "Home" && list[1].name == "Café" && !list[1].secured);
    let join = Join { name: "Home".into(), station: list[0].station.clone(), password: "password1".into(), address: None };
    assert!(matches!(run(to.as_mut(), &mut code, &Op::Join(join.clone())), Ok(Outcome::Joined(Some(_)))));
    assert!(run(to.as_mut(), &mut code, &Op::Forget { name: join.name, station: join.station }) == Ok(Outcome::Away));

    let config = "[Interface]\nPrivateKey = x\n[Peer]\n";
    assert!(matches!(run(to.as_mut(), &mut code, &Op::WireGuard(config.into())), Ok(Outcome::Info(i)) if i.wireguard));
    assert!(matches!(run(to.as_mut(), &mut code, &Op::WireGuard(String::new())), Ok(Outcome::Info(i)) if !i.wireguard));
    for op in [Op::UsbSpeed(0), Op::Restart, Op::FactoryReset] {
        assert!(run(to.as_mut(), &mut code, &op) == Ok(Outcome::Away));
    }
    code.clear();
    assert!(load(&mut to, &mut code).settings.passcode.is_empty());

    if let Ok(ip) = way.parse() {
        let image = vec![5u8; 3_000_001];
        let text = format!("261116115828|{}", to_hex(&openaurga_client::firmware::sum(&image)));
        let fetch = |_: &str, path: &str, _: &mut dyn FnMut(u8)| Ok(if path.ends_with("txt") { text.clone().into() } else { image.clone() });
        let done = openaurga_client::firmware::update(ip, "", &fetch, &mut |s| println!("{s:?}"));
        assert_eq!(done, Ok(261_116_115_828));
    }
    println!("ALL PASSED over {way}");
}
