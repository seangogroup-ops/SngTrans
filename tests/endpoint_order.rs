//! Kiểm thử thứ tự endpoint và dịch nhiều khúc. Nằm file riêng (= tiến trình riêng) vì dùng chung
//! trạng thái toàn cục (mạng giả, bộ nhớ đệm, độ trễ đã đo) với tests/core.rs; các phần dưới đây chạy tuần tự trong một hàm.

use sngtrans::translate::{self, TrError};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn host(url: &str) -> String {
    url.split("://").nth(1).unwrap().split('/').next().unwrap().to_string()
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// Mạng giả "dội lại" đúng chữ được gửi đi (để kiểm tra khâu ghép khúc) và ghi lại các lần gọi.
fn echo_net(calls: &Arc<Mutex<Vec<String>>>) -> Arc<translate::Fetcher> {
    let c = calls.clone();
    Arc::new(move |url: &str| {
        c.lock().unwrap().push(url.to_string());
        let q = unescape(url.split("&q=").nth(1).unwrap());
        Ok(format!("[[[\"{}\",\"{}\"]],null,\"en\"]", q, q).into_bytes())
    })
}

#[test]
fn endpoints_and_chunks() {
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    // ---- 1. Endpoint hỏng (kiểu bị proxy chặn 403) phải tụt xuống cuối hàng, không bị thử đầu tiên mãi.
    let c = calls.clone();
    translate::set_fetcher(Some(Arc::new(move |url: &str| {
        c.lock().unwrap().push(host(url));
        if host(url) == "translate.google.com" {
            return Err(TrError::Other("HTTP 403".into()));
        }
        Ok(br#"[[["ok","ok"]],null,"en"]"#.to_vec())
    })));
    translate::reset_network();
    translate::clear_cache();
    for i in 0..3 {
        translate::translate(&format!("warm up {}", i), "vi", "en", false, None).unwrap(); // thăm dò endpoint chưa đo
    }
    calls.lock().unwrap().clear();
    for i in 0..10 {
        translate::translate(&format!("later {}", i), "vi", "en", false, None).unwrap();
    }
    let seen = calls.lock().unwrap().clone();
    assert_eq!(seen.len(), 10, "mỗi lần dịch chỉ một lần gọi (endpoint đầu sống): {:?}", seen);
    assert!(
        seen.iter().all(|h| h != "translate.google.com"),
        "endpoint hỏng không còn bị thử đầu tiên: {:?}",
        seen
    );

    // ---- 2. Khúc giống hệt nhau chỉ gọi mạng một lần, và ghép lại đúng thứ tự.
    translate::reset_network();
    translate::clear_cache();
    calls.lock().unwrap().clear();
    translate::set_fetcher(Some(echo_net(&calls)));
    let r = translate::translate("Hello.你好。Hello.你好。", "vi", "en", false, Some(("auto", "vi"))).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 2, "4 khúc, 2 khúc duy nhất -> 2 lần gọi");
    assert_eq!(r.translation, "Hello.你好。Hello.你好。", "ghép đúng thứ tự");

    // ---- 3. Một khúc lỗi thì cả lần dịch báo lỗi (không trả bản dịch thiếu).
    translate::reset_network();
    translate::clear_cache();
    translate::set_fetcher(Some(Arc::new(|url: &str| {
        let q = unescape(url.split("&q=").nth(1).unwrap());
        if q.contains('你') {
            Err(TrError::Other("HTTP 500".into()))
        } else {
            Ok(format!("[[[\"{}\",\"{}\"]],null,\"en\"]", q, q).into_bytes())
        }
    })));
    assert!(translate::translate("Hello.你好。", "vi", "en", false, Some(("auto", "vi"))).is_err());

    // ---- 4. Sau lỗi, lần dịch kế vẫn chạy được (suất song song đã được trả lại).
    translate::reset_network();
    translate::clear_cache();
    calls.lock().unwrap().clear();
    translate::set_fetcher(Some(echo_net(&calls)));
    for i in 0..6 {
        let t = format!("Hello {}.你好 {}。", i, i);
        let r = translate::translate(&t, "vi", "en", false, Some(("auto", "vi"))).unwrap();
        assert_eq!(r.translation, t);
    }

    // ---- 5. Nhiều khúc: chạy song song nhưng không quá 4 khúc cùng lúc, và ghép đúng thứ tự.
    translate::reset_network();
    translate::clear_cache();
    let inflight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    {
        let (inflight, peak) = (inflight.clone(), peak.clone());
        translate::set_fetcher(Some(Arc::new(move |url: &str| {
            let now = inflight.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30)); // đủ lâu để các khúc chồng lên nhau
            let q = unescape(url.split("&q=").nth(1).unwrap());
            inflight.fetch_sub(1, Ordering::SeqCst);
            Ok(format!("[[[\"{}\",\"{}\"]],null,\"en\"]", q, q).into_bytes())
        })));
    }
    let many: String = (0..6).map(|i| format!("Hello {}.你好 {}。", i, i)).collect(); // 12 khúc khác nhau (đổi hệ chữ)
    let r = translate::translate(&many, "vi", "en", false, Some(("auto", "vi"))).unwrap();
    assert_eq!(r.translation, many, "12 khúc ghép đúng thứ tự");
    let p = peak.load(Ordering::SeqCst);
    assert!((2..=4).contains(&p), "song song nhưng không quá 4 khúc cùng lúc, thấy {}", p);

    // ---- 6. Bộ nhớ đệm kiểu LRU: mục vừa dùng lại không bị loại trước mục cũ hơn.
    translate::reset_network();
    translate::clear_cache();
    calls.lock().unwrap().clear();
    translate::set_fetcher(Some(echo_net(&calls)));
    let tr = |i: usize| translate::translate(&format!("word{}", i), "vi", "en", false, Some(("auto", "vi"))).unwrap();
    for i in 0..translate::CACHE_MAX {
        tr(i); // đầy bộ nhớ đệm
    }
    assert_eq!(calls.lock().unwrap().len(), translate::CACHE_MAX);
    tr(0); // dùng lại mục cũ nhất: trúng đệm, và giờ nó là mục mới dùng nhất
    assert_eq!(calls.lock().unwrap().len(), translate::CACHE_MAX, "trúng đệm thì không gọi mạng");
    tr(translate::CACHE_MAX); // mục mới: phải loại mục lâu nhất chưa dùng (word1), không phải word0
    assert_eq!(calls.lock().unwrap().len(), translate::CACHE_MAX + 1);
    tr(0);
    assert_eq!(calls.lock().unwrap().len(), translate::CACHE_MAX + 1, "word0 còn trong đệm");
    tr(1);
    assert_eq!(calls.lock().unwrap().len(), translate::CACHE_MAX + 2, "word1 đã bị loại");
    translate::set_fetcher(None);
}
