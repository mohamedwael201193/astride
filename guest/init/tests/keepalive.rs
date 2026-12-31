//! A connection to init whose far end is gone, as the worker's is after a
//! wake or a move, is closed by init within a minute.

mod common;

use std::time::Duration;

use common::{assets, start};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// HTTP/2's client preface, then an empty SETTINGS frame: a connection begun,
/// whose far end then answers nothing, its pings among them.
const BEGUN: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\x00\x00\x00\x04\x00\x00\x00\x00\x00";

#[tokio::test]
async fn a_connection_whose_far_end_answers_nothing_is_closed_within_a_minute() {
    let assets = assets();
    let (running, _channel) = start(&assets).await;
    let mut silent = tokio::net::UnixStream::connect(assets.directory.path().join("channel"))
        .await
        .expect("init takes the connection");
    silent
        .write_all(BEGUN)
        .await
        .expect("the connection is begun");
    let closed = tokio::time::timeout(Duration::from_secs(60), async {
        let mut taken = vec![0; 4096];
        loop {
            match silent.read(&mut taken).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
        }
    })
    .await;
    assert!(
        closed.is_ok(),
        "init still holds a connection that answers nothing after a minute"
    );
    drop(running);
}

/// In a machine on several workers init's own answer may be what is late, by
/// more than ten seconds: a far end heard only then is not taken for gone.
#[tokio::test]
async fn a_connection_whose_far_end_is_heard_after_twenty_seconds_is_kept() {
    const PING: u8 = 6;
    let assets = assets();
    let (running, _channel) = start(&assets).await;
    let mut late = tokio::net::UnixStream::connect(assets.directory.path().join("channel"))
        .await
        .expect("init takes the connection");
    late.write_all(BEGUN)
        .await
        .expect("the connection is begun");
    let asked = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let mut head = [0; 9];
            late.read_exact(&mut head).await.expect("a frame's head");
            let long = u32::from_be_bytes([0, head[0], head[1], head[2]]) as usize;
            let mut body = vec![0; long];
            late.read_exact(&mut body).await.expect("a frame's body");
            if head[3] == PING && head[4] & 1 == 0 {
                return body;
            }
        }
    })
    .await
    .expect("init asks whether its far end is there");
    tokio::time::sleep(Duration::from_secs(20)).await;
    let mut answer = vec![0, 0, 8, PING, 1, 0, 0, 0, 0];
    answer.extend(asked);
    late.write_all(&answer).await.expect("the answer is taken");
    let mut taken = vec![0; 4096];
    let closed = tokio::time::timeout(Duration::from_secs(8), async {
        while !matches!(late.read(&mut taken).await, Ok(0) | Err(_)) {}
    })
    .await;
    assert!(
        closed.is_err(),
        "init closed a connection that had answered"
    );
    drop(running);
}

/// Replaces init's library with another build of it.
async fn replaced(
    assets: &common::Assets,
    running: &mut virtax_program::testing::Running,
    channel: &tonic::transport::Channel,
) {
    use virtax_init_proto::init::ReplaceRequest;
    use virtax_init_proto::init::root_client::RootClient;
    let mut other = std::fs::read(common::built_library()).expect("the library is readable");
    other.extend_from_slice(b"another version");
    let next = common::put(assets.directory.path(), &other);
    RootClient::new(channel.clone())
        .replace(ReplaceRequest { library: next })
        .await
        .expect("the library is replaced");
    let _ = running;
}

/// A connection the library before held, its far end gone, is let go when the
/// library is handed on, without waiting for a ping: what a machine carried
/// onto a new library does with the connections its old one never closed.
#[tokio::test]
async fn a_connection_the_library_before_held_is_let_go_at_the_hand_off() {
    let assets = assets();
    let (mut running, channel) = start(&assets).await;
    let mut silent = tokio::net::UnixStream::connect(assets.directory.path().join("channel"))
        .await
        .expect("init takes the connection");
    silent
        .write_all(BEGUN)
        .await
        .expect("the connection is begun");
    let mut taken = vec![0; 4096];
    let _ = tokio::time::timeout(Duration::from_millis(200), silent.read(&mut taken)).await;
    let handed = std::time::Instant::now();
    replaced(&assets, &mut running, &channel).await;
    let closed = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            match silent.read(&mut taken).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "still held a minute after the hand-off");
    let after = handed.elapsed();
    println!(
        "the old connection was let go {} ms after the hand-off",
        after.as_millis()
    );
    assert!(
        after < Duration::from_secs(5),
        "let go only after {after:?}: by a ping, not by the hand-off"
    );
    drop(running);
}
