use super::*;
use crate::Source;
use serde_json::json;

const NOW: i64 = 1_800_000_000;

fn connection() -> Connection {
    let code = r#"return {
        sdk=2, name="Plant", size={1,1}, render=function() end, requests={},
        connection={
            server="https://api.example.org", token={authorization="bearer"},
            accept={success=true}, expired={code={2101019}},
            login={
                fields={
                    {key="email", type="email"},
                    {key="password", type="password"},
                    {key="app", label="App ID"}
                },
                request={
                    path="/token", query={appId="{app}"},
                    body={email="{email}", password="{password:sha256}"}
                },
                token="access_token", expires="expires_in", keep={user="uid"},
                accounts={
                    request={method="POST", path="/plants", body={size=50, userId="{user}"}},
                    list="data.plants", id="id", name="name"
                }
            }
        }
    }"#;
    let source = Source {
        code: code.into(),
        ..Default::default()
    };
    source.inspect().unwrap().connection.unwrap()
}

fn typed() -> BTreeMap<String, String> {
    [
        ("email", " owner@example.org "),
        ("password", "abc"),
        ("app", " app-1 "),
    ]
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .into()
}

fn token_reply() -> Value {
    json!({"success":true,"access_token":"sample-token","uid":42,
        "refresh_token":"unused","expires_in":"5183999"})
}

#[test]
fn a_login_sends_details_once_and_keeps_only_the_session() {
    let connection = connection();
    let mut calls = Vec::new();
    let (mut session, choices) = connection
        .sign_in_with(&typed(), NOW, |request, values, token| {
            calls.push(request.identity());
            if token.is_none() {
                assert_eq!(
                    serde_json::to_value(values).unwrap(),
                    json!({"email":"owner@example.org","password":"abc","app":"app-1"})
                );
                return Ok(token_reply());
            }
            assert_eq!(
                token,
                Some((Scheme::Authorization("bearer"), "sample-token"))
            );
            assert_eq!(serde_json::to_value(values).unwrap(), json!({"user":42}));
            let plants: Vec<_> = (1..=51)
                .map(|id| json!({"id":id,"name":format!(" Home\n{id} "),"address":"private"}))
                .collect();
            Ok(json!({"success":true,"data":{"plants":plants}}))
        })
        .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!((choices.len(), choices[0].name.as_str()), (50, "Home1"));
    assert_eq!(session.token, "sample-token");
    assert_eq!(session.expires, Some(NOW + 5_183_999));
    session.choose(&choices[49]);
    assert_eq!(
        serde_json::to_value(&session.values).unwrap(),
        json!({"account":50,"user":42})
    );
}

#[test]
fn details_are_checked_before_anything_is_sent() {
    for (key, value) in [
        ("email", ""),
        ("email", "owner"),
        ("email", "a b@example.org"),
        ("email", "a@b@c"),
        ("password", "   "),
        ("app", "x\ny"),
    ] {
        let mut details = typed();
        details.insert(key.into(), value.into());
        let result = connection().sign_in_with(&details, NOW, |_, _, _| panic!("sent"));
        assert_eq!(result.err(), Some(SignInError::Invalid), "{key}={value:?}");
    }
    let mut missing = typed();
    missing.remove("app");
    let result = connection().sign_in_with(&missing, NOW, |_, _, _| panic!("sent"));
    assert_eq!(result.err(), Some(SignInError::Invalid));
    let elsewhere = connection().sign_in("https://other.example.org", &typed(), NOW);
    assert_eq!(elsewhere.err(), Some(SignInError::Invalid));
}

#[test]
fn failures_are_told_apart_and_never_retried() {
    use SignInError::*;
    let with = |key: &str, value: Value| {
        let mut reply = token_reply();
        reply[key] = value;
        Ok(reply)
    };
    for (reply, expected) in [
        (Err(feed::DENIED), Rejected),
        (Err(feed::OFFLINE), Unavailable),
        (Ok(json!({"success":false})), Rejected),
        (Ok(json!({"success":false,"code":2101019})), Rejected),
        (with("access_token", json!("t\r\nX: y")), Unavailable),
        (with("access_token", Value::Null), Unavailable),
        (with("expires_in", json!(0)), Unavailable),
        (with("expires_in", Value::Null), Unavailable),
        (with("uid", json!({"id":1})), Unavailable),
    ] {
        let mut calls = 0;
        let result = connection().sign_in_with(&typed(), NOW, |_, _, _| {
            calls += 1;
            reply.clone()
        });
        assert_eq!((result.err(), calls), (Some(expected), 1));
    }
    for (plants, expected) in [
        (json!([]), Empty),
        (Value::Null, Empty),
        (json!("x"), Unavailable),
        (json!([{"name":"No ID"}]), Unavailable),
        (json!([{"id":1},{"id":1}]), Unavailable),
    ] {
        let result = connection().sign_in_with(&typed(), NOW, |_, _, token| {
            Ok(match token {
                None => token_reply(),
                Some(_) => json!({"success":true,"data":{"plants":plants}}),
            })
        });
        assert_eq!(result.err(), Some(expected));
    }
}
