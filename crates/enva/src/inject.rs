//! Environment variable interpolation for injected secrets.
//!
//! Secrets may reference earlier variables with `$NAME` or `${NAME}`. A
//! backslash escapes a literal dollar sign (`\$`). Unknown variables resolve to
//! an empty string, matching shell-style expansion without failing injection.

use std::collections::BTreeMap;

/// Resolves references in `ordered`, preserving assignment order so later
/// secrets can reference earlier ones.
pub fn resolve_ordered_env_pairs(ordered: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut resolved: BTreeMap<String, String> = BTreeMap::new();
    let mut ordered_pairs = Vec::with_capacity(ordered.len());
    for (key, raw_value) in ordered {
        let value = resolve_var_refs(&raw_value, &resolved);
        resolved.insert(key.clone(), value.clone());
        ordered_pairs.push((key, value));
    }
    ordered_pairs
}

/// Resolves references and returns an ordered map.
pub fn interpolate_env(ordered: Vec<(String, String)>) -> BTreeMap<String, String> {
    resolve_ordered_env_pairs(ordered).into_iter().collect()
}

/// Expands `$NAME` and `${NAME}` references in `input`.
pub fn resolve_var_refs(input: &str, env: &BTreeMap<String, String>) -> String {
    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut index = 0;
    let mut copied = 0;

    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 1 < bytes.len() && bytes[index + 1] == b'$' {
            output.push_str(&input[copied..index]);
            output.push('$');
            index += 2;
            copied = index;
        } else if bytes[index] == b'$' {
            output.push_str(&input[copied..index]);
            index += 1;
            if index < bytes.len() && bytes[index] == b'{' {
                index += 1;
                let start = index;
                while index < bytes.len() && bytes[index] != b'}' {
                    index += 1;
                }
                let name = &input[start..index];
                if index < bytes.len() {
                    index += 1;
                }
                append_value(&mut output, name, env);
            } else {
                let start = index;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                {
                    index += 1;
                }
                if index == start {
                    output.push('$');
                } else {
                    append_value(&mut output, &input[start..index], env);
                }
            }
            copied = index;
        } else {
            index += 1;
        }
    }

    output.push_str(&input[copied..]);
    output
}

fn append_value(output: &mut String, name: &str, env: &BTreeMap<String, String>) {
    if let Some(value) = env.get(name) {
        output.push_str(value);
    } else if let Ok(value) = std::env::var(name) {
        output.push_str(&value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_known_var() {
        let mut env = BTreeMap::new();
        env.insert("HOST".into(), "localhost".into());
        assert_eq!(
            resolve_var_refs("http://$HOST:8080", &env),
            "http://localhost:8080"
        );
    }

    #[test]
    fn handles_braced_syntax() {
        let mut env = BTreeMap::new();
        env.insert("DB".into(), "postgres".into());
        assert_eq!(resolve_var_refs("${DB}://host", &env), "postgres://host");
    }

    #[test]
    fn unknown_vars_become_empty() {
        let env = BTreeMap::new();
        assert_eq!(
            resolve_var_refs("prefix-$ENVA_UNKNOWN_VAR-suffix", &env),
            "prefix--suffix"
        );
    }

    #[test]
    fn escaped_dollar_preserved() {
        let env = BTreeMap::new();
        assert_eq!(resolve_var_refs("cost is \\$5", &env), "cost is $5");
    }

    #[test]
    fn bare_dollar_preserved() {
        let env = BTreeMap::new();
        assert_eq!(resolve_var_refs("price $", &env), "price $");
    }

    #[test]
    fn non_ascii_text_is_preserved() {
        let env = BTreeMap::new();
        assert_eq!(
            resolve_var_refs("数据库 password-密码 🔑", &env),
            "数据库 password-密码 🔑"
        );
        let mut with_var = BTreeMap::new();
        with_var.insert("KEY".into(), "密钥".into());
        assert_eq!(
            resolve_var_refs("前缀-${KEY}-后缀🔑", &with_var),
            "前缀-密钥-后缀🔑"
        );
    }

    #[test]
    fn interpolation_chains_ordered_vars() {
        let ordered = vec![
            ("A".into(), "hello".into()),
            ("B".into(), "$A world".into()),
            ("C".into(), "${B}!".into()),
        ];
        let result = interpolate_env(ordered);
        assert_eq!(result["A"], "hello");
        assert_eq!(result["B"], "hello world");
        assert_eq!(result["C"], "hello world!");
    }

    #[test]
    fn ordered_pairs_preserve_assignment_order() {
        let ordered = vec![
            ("ZZZ".into(), "hello".into()),
            ("AAA".into(), "$ZZZ world".into()),
        ];
        let result = resolve_ordered_env_pairs(ordered);
        assert_eq!(
            result,
            vec![
                ("ZZZ".to_string(), "hello".to_string()),
                ("AAA".to_string(), "hello world".to_string()),
            ]
        );
    }
}
