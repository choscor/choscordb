use crate::resp::Request;

pub(crate) struct Refusal(pub(crate) &'static str);

const LIVE: &str = "ChoscorDB cannot show a live feed. Use redis-cli for SUBSCRIBE and MONITOR.";
const CONNECTION: &str = "ChoscorDB manages the sign-in and the protocol of this connection. Change them in the connection.";

fn second_is(command: &Request, words: &[&str]) -> bool {
    command.get(1).is_some_and(|word| {
        words
            .iter()
            .any(|expected| word.eq_ignore_ascii_case(expected.as_bytes()))
    })
}

pub(crate) fn refusal(name: &str, command: &Request) -> Option<Refusal> {
    let reason = match name {
        "MONITOR" | "PSUBSCRIBE" | "SSUBSCRIBE" | "SUBSCRIBE" | "SYNC" | "PSYNC" => LIVE,
        "AUTH" | "HELLO" | "QUIT" | "RESET" => CONNECTION,
        "CLIENT" if second_is(command, &["REPLY", "TRACKING"]) => CONNECTION,
        _ => return None,
    };
    Some(Refusal(reason))
}
