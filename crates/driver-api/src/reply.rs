pub fn send_reply<T>(reply: tokio::sync::oneshot::Sender<T>, value: T) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a dropped receiver means the requester stopped waiting; no caller is left to report to"
    )]
    let _ = reply.send(value);
}
