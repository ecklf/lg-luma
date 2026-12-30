//! The only Lua values allowed to survive a render.
use super::{invalid, valid_key};
use mlua::{Result, Table, Value as LuaValue};
use serde_json::{Map, Value};

const KEYS: usize = 16;
const ITEMS: usize = 32;
const CHARS: usize = 128;
const BYTES: usize = 4 * 1024;

fn valid_scalar(value: &Value) -> bool {
    match value {
        Value::Bool(_) => true,
        Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
        Value::String(s) => s.chars().nth(CHARS).is_none(),
        _ => false,
    }
}

/// Validate both returned state and untrusted state read back from disk.
pub fn valid_state(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    object.len() <= KEYS
        && object.iter().all(|(key, value)| {
            valid_key(key)
                && match value {
                    Value::Array(items) => items.len() <= ITEMS && items.iter().all(valid_scalar),
                    _ => valid_scalar(value),
                }
        })
        // Count JSON escaping and punctuation without allocating an oversized buffer.
        && serde_json::to_writer(&mut [0; BYTES][..], value).is_ok()
}

fn scalar(value: LuaValue, remaining: &mut usize) -> Result<Value> {
    match value {
        LuaValue::Boolean(b) => Ok(Value::Bool(b)),
        LuaValue::Integer(i) => Ok(Value::from(i)),
        LuaValue::Number(n) if n.is_finite() => Ok(Value::from(n)),
        LuaValue::String(s) => {
            // Reusing one Lua string many times must not multiply host allocations.
            let text = s.to_str()?;
            if text.len() > *remaining || text.chars().nth(CHARS).is_some() {
                return Err(invalid(
                    "State strings allow 128 characters, 4 KiB total state",
                ));
            }
            *remaining -= text.len();
            Ok(Value::String(text.to_owned()))
        }
        _ => Err(invalid(
            "Expected a boolean, finite number or string in state",
        )),
    }
}

fn array(table: Table, remaining: &mut usize) -> Result<Value> {
    let len = table.raw_len();
    if len > ITEMS {
        return Err(invalid("State arrays allow at most 32 items"));
    }
    // Lua's length is only a border, not proof of density. Visit every raw key,
    // reject outliers before narrowing to usize, and leave holes null (invalid).
    let mut items = vec![Value::Null; len];
    table.for_each::<LuaValue, LuaValue>(|key, value| {
        let LuaValue::Integer(index) = key else {
            return Err(invalid("Expected integer state array indices"));
        };
        if !(1..=len as mlua::Integer).contains(&index) {
            return Err(invalid("Expected a dense state array starting at 1"));
        }
        items[index as usize - 1] = scalar(value, remaining)?;
        Ok(())
    })?;
    Ok(Value::Array(items))
}

pub(super) fn parse(card: &Table) -> Result<Option<Value>> {
    let table = match card.raw_get::<LuaValue>("state")? {
        LuaValue::Nil => return Ok(None),
        LuaValue::Table(table) => table,
        _ => return Err(invalid("State must be an object")),
    };
    let mut object = Map::new();
    let mut remaining = BYTES;
    table.for_each::<LuaValue, LuaValue>(|key, value| {
        let LuaValue::String(key) = key else {
            return Err(invalid("State requires string keys"));
        };
        let key = key.to_str()?;
        if object.len() == KEYS || !valid_key(&key) {
            return Err(invalid("State allows up to 16 ASCII identifier keys"));
        }
        let value = match value {
            LuaValue::Table(items) => array(items, &mut remaining)?,
            _ => scalar(value, &mut remaining)?,
        };
        object.insert(key.to_owned(), value);
        Ok(())
    })?;
    let value = Value::Object(object);
    if !valid_state(&value) {
        return Err(invalid(
            "State must fit in 4 KiB and arrays must have no gaps",
        ));
    }
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mlua::Lua;
    use serde_json::json;

    fn read(code: &str) -> Result<Option<Value>> {
        let lua = Lua::new();
        let card = lua.load(code).eval::<Table>().unwrap();
        parse(&card)
    }

    #[test]
    fn optional_raw_state_preserves_types_and_empty_values() {
        assert_eq!(
            read("return setmetatable({}, {__index=error})").unwrap(),
            None
        );
        assert_eq!(read("return {state={}}").unwrap(), Some(json!({})));
        let state = read(
            "local mt={__pairs=error,__len=error,__index=error}
             local a=setmetatable({[3]='三', [2]=false, [1]=-1.5}, mt)
             return {state=setmetatable({n=math.maxinteger, a_2=a, empty={}}, mt)}",
        )
        .unwrap();
        assert_eq!(
            state,
            Some(json!({"n": i64::MAX, "a_2": [-1.5, false, "三"], "empty": []}))
        );
    }

    #[test]
    fn rejects_coercions_mixed_keys_sparse_arrays_and_cycles() {
        for expr in [
            "false",
            "1",
            "'yes'",
            "{1}",
            "{[true]=1}",
            "{['é']=1}",
            "{['9foo']=1}",
            "{x=0/0}",
            "{x=math.huge}",
            "{x=string.char(255)}",
            "{x=function() end}",
            "{x={y=2}}",
            "{x={{1}}}",
            "{x={1,tag=true}}",
            "{x={1,[3]=3}}",
            "{x={[0]=0}}",
            "{x={['1']=1}}",
            "{x={[1.5]=2}}",
            "{x={1,[4294967297]=2}}",
        ] {
            assert!(read(&format!("return {{state={expr}}}")).is_err(), "{expr}");
        }
        assert!(read("local t={} t.x=t return {state=t}").is_err());
        assert!(read("local t={} t[1]=t return {state={a=t}}").is_err());
    }

    #[test]
    fn bounds_keys_array_length_unicode_and_encoded_bytes() {
        for (limit, code) in [
            (
                16,
                "local t={} for i=1,n do t['k'..i]=i end return {state=t}",
            ),
            (
                32,
                "local t={} for i=1,n do t[i]=i end return {state={a=t}}",
            ),
            (128, "return {state={s=string.rep('🍋',n)}}"),
        ] {
            assert!(read(&format!("local n={limit}; {code}")).is_ok());
            assert!(read(&format!("local n={limit}+1; {code}")).is_err());
        }
        let code = "local t={} for i=1,31 do t[i]=string.rep('x',128) end
            t[32]=string.rep('x',24)..suffix return {state={a=t}}";
        let value = read(&format!("local suffix='x'; {code}")).unwrap().unwrap();
        assert_eq!(serde_json::to_vec(&value).unwrap().len(), BYTES);
        // A quote adds one byte of JSON escaping without changing the string length.
        assert!(read(&format!("local suffix='\"'; {code}")).is_err());
    }

    #[test]
    fn disk_validation_checks_shape_before_serializing() {
        assert!(valid_state(&json!({"a": [true, 1, ""]})));
        for bad in [
            json!([]),
            json!({"bad key": 1}),
            json!({"a": null}),
            json!({"a": [null]}),
            json!({"a": {}}),
            json!({"a": [[1]]}),
            json!({"a": vec![1; 33]}),
            json!({"a": "🍋".repeat(129)}),
            json!({"a": vec!["\0".repeat(128); 6]}),
        ] {
            assert!(!valid_state(&bad));
        }
    }
}
