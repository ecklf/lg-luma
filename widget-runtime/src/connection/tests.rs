use super::*;
use crate::Source;
use serde_json::json;

fn connection(fields: &str) -> Connection {
    let source = Source {
        code: format!(
            "return {{sdk=2,name='A',size={{1,1}},render=function() end,requests={{}},
            connection={{{fields}}}}}"
        ),
        ..Default::default()
    };
    source.inspect().unwrap().connection.unwrap()
}

fn request(path: &str) -> Request {
    Request {
        path: path.into(),
        method: Method::Get,
        query: Values::new(),
        body: None,
        refresh: None,
        image: false,
    }
}

#[test]
fn servers_are_bare_origins_and_lan_addresses_are_private() {
    for (text, lan, expected) in [
        (
            "https://api.example.org",
            false,
            Some("https://api.example.org"),
        ),
        (
            "https://API.example.org:8443/",
            false,
            Some("https://api.example.org:8443"),
        ),
        (
            " 192.168.1.10:8989 ",
            true,
            Some("http://192.168.1.10:8989"),
        ),
        ("https://10.0.0.2/", true, Some("https://10.0.0.2")),
        ("http://api.example.org", false, None),
        ("https://api.example.org/v1", false, None),
        ("https://api.example.org?x=1", false, None),
        ("https://user@api.example.org", false, None),
        ("https://192.168.1.10", false, None),
        ("8.8.8.8", true, None),
        ("127.0.0.1:80", true, None),
        ("plex.local:32400", true, None),
        ("192.168.1.10/api", true, None),
        ("", true, None),
        ("", false, None),
    ] {
        assert_eq!(origin(text, lan).as_deref(), expected, "{text}");
    }
}

#[test]
fn a_request_never_leaves_the_approved_server() {
    let none = Values::new();
    let host = "https://api.example.org";
    assert_eq!(
        request("/@evil.example/").url(host, false, &none).unwrap(),
        "https://api.example.org/@evil.example/"
    );
    // A path cannot extend the host, even if one bypassed the parser.
    for path in [
        "",
        "@evil.example/",
        ".evil.example/",
        ":8443/",
        "/a#b",
        "/a\\b",
    ] {
        assert!(request(path).url(host, false, &none).is_none(), "{path}");
    }
    for (server, lan) in [
        ("http://192.168.1.10:8989", false),
        ("https://api.example.org", true),
        ("http://192.168.1.10:8989/", true),
        ("", false),
    ] {
        assert!(request("/").url(server, lan, &none).is_none(), "{server}");
    }
    let lan = connection("server='lan',token='bearer'");
    let access = |server, token| Access {
        connection: &lan,
        server,
        token,
        username: None,
        values: &none,
    };
    for (server, token) in [
        ("https://api.example.org", "test-only"),
        ("http://192.168.1.10", ""),
        ("http://192.168.1.10", "a\r\nHost: evil"),
    ] {
        let result = access(server, token).json(&request("/"));
        assert_eq!(result, Err("Invalid connection".into()));
        assert!(!access(server, token).act(&request("/")));
    }
}

#[test]
fn placeholders_keep_types_and_drop_absent_fields() {
    let values: Values = serde_json::from_value(json!({"account":10,"user":null})).unwrap();
    let mut history = request("/history");
    history.query = serde_json::from_value(json!({"plant":"{account}","user":"{user}"})).unwrap();
    assert_eq!(
        history
            .url("https://api.example.org", false, &values)
            .unwrap(),
        "https://api.example.org/history?plant=10"
    );
    let body = json!({"id":"{account}","userId":"{user}","list":["{account}","{user}",1],
        "text":"a {account}","empty":"{}","open":"{account"});
    assert_eq!(
        fill(&body, &values).unwrap(),
        json!({"id":10,"list":[10,1],"text":"a {account}","empty":"{}","open":"{account"})
    );
    let secret: Values = serde_json::from_value(json!({"password":"abc"})).unwrap();
    assert_eq!(
        fill(&json!("{password:sha256}"), &secret).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn replies_can_report_a_refusal_or_an_expired_session() {
    let rules = connection(
        "server='https://api.example.org',token={authorization='bearer'},
        accept={success=true},message='msg',expired={code={2101019,'E1'},['error.kind']={'expired'}}",
    );
    assert_eq!(rules.scheme(), Scheme::Authorization("bearer"));
    for (reply, expected) in [
        (json!({"success":true,"x":1}), Ok(())),
        (json!({"success":"true"}), Ok(())),
        (
            json!({"success":false,"code":2101019}),
            Err(Failure::Denied),
        ),
        (
            json!({"success":false,"code":"2101019"}),
            Err(Failure::Denied),
        ),
        (json!({"success":true,"code":"E1"}), Err(Failure::Denied)),
        (json!({"error":{"kind":"expired"}}), Err(Failure::Denied)),
        (
            json!({"success":false,"code":7}),
            Err("Request refused".into()),
        ),
        (
            json!({"success":false,"code":7,"msg":" No\n such\u{0} plant "}),
            Err("No such plant".into()),
        ),
        (
            json!({"msg":"x".repeat(200)}),
            Err("x".repeat(80).as_str().into()),
        ),
        (json!({"msg":{"a":1}}), Err("Request refused".into())),
        (json!([]), Err("Request refused".into())),
    ] {
        assert_eq!(rules.check(&reply), expected, "{reply}");
    }
    let plain = connection("server='lan',token='bearer'");
    assert_eq!(plain.check(&json!([1])), Ok(()));
}
