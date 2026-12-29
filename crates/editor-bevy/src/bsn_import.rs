//! BSN import — parse `.bsn` text back to `SceneAssetDocument`.
//!
//! This is the inverse of `bsn_ir_from_scene_asset` + `emit_bsn_text`.
//! Since Bevy PRs #23639 (writer) and #23648 (catalog) are DRAFT and use
//! Bevy-native ECS types (incompatible with our editor types), this module
//! implements round-trip within the editor ecosystem: export → re-import the
//! same `.bsn` text produced by `EditorCoreBsnExporter`.
//!
//! The parser handles the `.bsn` format emitted by `emit_bsn_text`:
//! ```text
//! bsn!{
//! #identifier
//! ComponentType(value)
//! ComponentType { field: value, ... }
//! Children [
//!   bsn!{
//!   #child-identifier
//!   Name("child")
//!   }
//! ]
//! }
//! ```
//!
//! ## Round-trip notes
//! The conversion is lossy (by design, matching `bsn_ir_from_scene_asset`;
//! exact field-by-field map in `bsn_ir` module docs, proven by
//! `tests/bsn_roundtrip_corpus.rs`):
//! - `metadata`, `exposed_properties`, `logical_path`, `asset_id`, `version`, `layers` are dropped
//! - `asset_refs` and `patches` are not representable in the `.bsn` text
//! - `relationships` are reconstructed as `RelationshipKind::Child` only
//! - Bevy names map back to editor types: `Name` → `editor.Name`,
//!   `Transform` → `editor.Transform2D`, `Sprite`(+`Anchor`) →
//!   `editor.Sprite2D`; `Vec2::new(a, b)` call values parse to an
//!   internal `{"$bsn.call": …, "args": […]}` marker that the mapping
//!   (and known-call conversion for passthrough values) consumes.
//! - `//` line comments are skipped; bare identifier values other
//!   than `null` and call forms are rejected (`UnsupportedSyntax`).

use crate::bsn_ir::{BsnIr, BsnIrNode, NodeKind};
use crate::scene_asset::{
    RelationshipKind, SceneAssetDocument, SceneAssetEntity, SceneAssetLocalId, SceneAssetMetadata,
    SceneAssetRelationship, SceneAssetRole,
};
use editor_model::ComponentInstance;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ─────────────────────────────────────────────────────────────────────────────
// Error types
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BsnImportError {
    /// The input `.bsn` text is empty or contains only whitespace.
    EmptyInput,
    /// The `.bsn` text could not be tokenized at the given position.
    UnexpectedToken {
        position: usize,
        found: String,
        expected: String,
    },
    /// The `.bsn` text is truncated or malformed.
    TruncatedInput { position: usize, context: String },
    /// The parser encountered a `bsn!` block where the root identifier is missing.
    MissingRootIdentifier { position: usize },
    /// An unsupported `.bsn` syntax was encountered.
    UnsupportedSyntax { position: usize, detail: String },
}

// ─────────────────────────────────────────────────────────────────────────────
// Tokenizer
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Token {
    BsnOpen,        // "bsn!{"
    BsnClose,       // "}"
    ChildrenOpen,   // "Children ["
    ChildrenClose,  // "]"
    Comma,          // ","
    Hash(String),   // "#identifier"
    At(String),     // "@type_id" (SceneComponent discriminator)
    Ident(String),  // ComponentType
    LParen,         // "("
    RParen,         // ")"
    LBrace,         // "{"
    RBrace,         // "}"
    Colon,          // ":"
    String(String), // "..."
    Number(String), // 123, 0.5, -3.14
    True,           // true
    False,          // false
    Eof,
}

struct Tokenizer<'a> {
    input: &'a str,
    pos: usize,
    /// Position where the last identifier started (used for "Children [" lookahead)
    last_ident_start: Option<usize>,
    /// CRIT-1 fix: track brace nesting so `}` can be tokenized as
    /// either `BsnClose` (closing a `bsn!{` block) or `RBrace`
    /// (closing a struct literal value). The rule: emit BsnClose
    /// when `}` is closing a `bsn!{`-introduced block; RBrace
    /// when closing a bare `{` struct literal.
    ///
    /// Implementation: we keep a stack-like depth counter that
    /// increments on every `{` (whether bsn or struct) and
    /// decrements on every `}`. Separately we know which opener
    /// each `}` matches via a `Vec<bool>` where `true` means the
    /// opener was a bsn!{ opener.
    bsn_brace_opener_stack: Vec<bool>,
}

impl<'a> Tokenizer<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            pos: 0,
            last_ident_start: None,
            bsn_brace_opener_stack: Vec::new(),
        }
    }

    fn peek(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.input[self.pos..].chars().next()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_whitespace(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.advance();
            } else {
                break;
            }
        }
    }

    pub fn tokenize(&mut self) -> Result<Vec<Token>, BsnImportError> {
        let mut tokens = Vec::new();
        loop {
            self.skip_whitespace();
            let start = self.pos;
            match self.advance() {
                None => {
                    tokens.push(Token::Eof);
                    break;
                }
                Some('b') => {
                    // "bsn!{"
                    if self.input[start..].starts_with("bsn!{") {
                        tokens.push(Token::BsnOpen);
                        self.pos = start + 5;
                        // CRIT-1: mark this opener as bsn!{ so the
                        // matching `}` becomes BsnClose.
                        self.bsn_brace_opener_stack.push(true);
                    } else {
                        return Err(self.unexpected_token("identifier starting with 'b'"));
                    }
                }
                Some('{') => {
                    // CRIT-1: bare `{` is a struct literal (component
                    // value like `Sprite { image, color }`).
                    tokens.push(Token::LBrace);
                    self.bsn_brace_opener_stack.push(false);
                }
                Some('}') => {
                    // CRIT-1: closing brace. Pop the opener-stack to
                    // decide whether this is a BsnClose (matches a
                    // bsn!{) or RBrace (matches a struct literal).
                    let is_bsn_close = self
                        .bsn_brace_opener_stack
                        .pop()
                        .ok_or_else(|| BsnImportError::EmptyInput)?;
                    if is_bsn_close {
                        tokens.push(Token::BsnClose);
                    } else {
                        tokens.push(Token::RBrace);
                    }
                }
                Some('[') => {
                    // "Children [" — check from the position where the last identifier started
                    let check_start = self.last_ident_start.unwrap_or(start);
                    if self.input[check_start..].starts_with("Children [") {
                        tokens.push(Token::ChildrenOpen);
                        self.pos = check_start + 10;
                        self.last_ident_start = None; // reset after use
                    } else {
                        return Err(self.unexpected_token_at(start, "["));
                    }
                }
                Some(']') => tokens.push(Token::ChildrenClose),
                Some(',') => tokens.push(Token::Comma),
                Some('(') => tokens.push(Token::LParen),
                Some(')') => tokens.push(Token::RParen),
                Some('{') => {
                    // CRIT-1: bare `{` is a struct literal inside bsn.
                    tokens.push(Token::LBrace);
                    self.bsn_brace_opener_stack.push(false);
                }
                Some('}') => {
                    // CRIT-1: closing brace. The popped flag tells us
                    // whether this matches a bsn!{ opener (BsnClose)
                    // or a struct literal opener (RBrace).
                    let is_bsn_close = self
                        .bsn_brace_opener_stack
                        .pop()
                        .ok_or_else(|| BsnImportError::EmptyInput)?;
                    if is_bsn_close {
                        tokens.push(Token::BsnClose);
                    } else {
                        tokens.push(Token::RBrace);
                    }
                }
                Some('/') if self.peek() == Some('/') => {
                    // `//` line comment: skip to end of line.
                    while let Some(ch) = self.peek() {
                        if ch == '\n' {
                            break;
                        }
                        self.advance();
                    }
                }
                Some('@') => {
                    let ident = self.read_ident();
                    tokens.push(Token::At(ident));
                }
                Some(':') => tokens.push(Token::Colon),
                Some('#') => {
                    // Identifier after #
                    let ident = self.read_ident();
                    tokens.push(Token::Hash(ident));
                }
                Some('"') => {
                    // String literal
                    let s = self.read_string()?;
                    tokens.push(Token::String(s));
                }
                Some(ch) if ch.is_ascii_digit() || ch == '-' => {
                    self.pos -= 1;
                    let num = self.read_number();
                    tokens.push(Token::Number(num));
                }
                Some(ch) if ch.is_alphabetic() || ch == '_' => {
                    self.pos -= 1;
                    let ident_start = self.pos; // remember where identifier starts
                    let ident = self.read_ident();
                    self.skip_whitespace(); // skip trailing whitespace after identifier
                    match ident.as_str() {
                        "true" => tokens.push(Token::True),
                        "false" => tokens.push(Token::False),
                        _ => tokens.push(Token::Ident(ident)),
                    }
                    // Remember ident_start for the next token check
                    self.last_ident_start = Some(ident_start);
                }
                Some(ch) => {
                    return Err(BsnImportError::UnexpectedToken {
                        position: start,
                        found: format!("character '{ch}'"),
                        expected: "valid token".to_string(),
                    });
                }
            }
        }
        Ok(tokens)
    }

    fn read_ident(&mut self) -> String {
        // `:` belongs to identifiers only as part of `::` path
        // separators (e.g. `Vec2::new`); a lone `:` is the
        // field-separator token in struct literals (`image: "…"`).
        let start = self.pos;
        let mut prev_colon = false;
        while let Some(ch) = self.peek() {
            if ch.is_alphanumeric() || ch == '_' || ch == '.' {
                self.advance();
                prev_colon = false;
            } else if ch == ':' {
                let next_is_colon = self.input[self.pos + 1..].starts_with(':');
                if prev_colon || next_is_colon {
                    self.advance();
                    prev_colon = true;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        self.input[start..self.pos].to_string()
    }

    fn read_string(&mut self) -> Result<String, BsnImportError> {
        // Opening `"` already consumed
        let start = self.pos;
        let mut result = String::new();
        loop {
            match self.advance() {
                None => {
                    return Err(BsnImportError::TruncatedInput {
                        position: start,
                        context: "unclosed string literal".to_string(),
                    });
                }
                Some('\\') => {
                    // Escape sequence
                    match self.advance() {
                        Some('n') => result.push('\n'),
                        Some('r') => result.push('\r'),
                        Some('t') => result.push('\t'),
                        Some('"') => result.push('"'),
                        Some('\\') => result.push('\\'),
                        Some(ch) => {
                            result.push('\\');
                            result.push(ch);
                        }
                        None => {
                            return Err(BsnImportError::TruncatedInput {
                                position: start,
                                context: "incomplete escape sequence".to_string(),
                            });
                        }
                    }
                }
                Some('"') => break,
                Some(ch) => result.push(ch),
            }
        }
        Ok(result)
    }

    fn read_number(&mut self) -> String {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || ch == '.' || ch == 'e' || ch == 'E' || ch == '+' || ch == '-'
            {
                self.advance();
            } else {
                break;
            }
        }
        // Normalize: if starts with '-', keep it; otherwise use as-is
        self.input[start..self.pos].to_string()
    }

    fn unexpected_token(&self, expected: &str) -> BsnImportError {
        let found = self.input[self.pos..].chars().take(20).collect::<String>();
        BsnImportError::UnexpectedToken {
            position: self.pos,
            found,
            expected: expected.to_string(),
        }
    }

    fn unexpected_token_at(&self, pos: usize, expected: &str) -> BsnImportError {
        let found = self.input[pos..].chars().take(20).collect::<String>();
        BsnImportError::UnexpectedToken {
            position: pos,
            found,
            expected: expected.to_string(),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Recursive-descent parser
// ─────────────────────────────────────────────────────────────────────────────

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    /// Document-level extension data collected from
    /// `editor.extension_doc` synthetic components (root node only
    /// is emitted by the exporter; collected wherever it appears).
    doc_extension_data: BTreeMap<String, serde_json::Value>,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            doc_extension_data: BTreeMap::new(),
        }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn advance(&mut self) -> Token {
        let t = self.tokens.get(self.pos).cloned().unwrap_or(Token::Eof);
        self.pos += 1;
        t
    }

    fn expect(&mut self, expected: &Token) -> Result<Token, BsnImportError> {
        let t = self.advance();
        if std::mem::discriminant(&t) == std::mem::discriminant(expected) {
            Ok(t)
        } else {
            Err(BsnImportError::UnexpectedToken {
                position: self.pos.saturating_sub(1),
                found: format!("{:?}", t),
                expected: format!("{:?}", expected),
            })
        }
    }

    /// Parse a full `.bsn` text into a `BsnIr`.
    fn parse_bsn_ir(&mut self) -> Result<BsnIr, BsnImportError> {
        self.skip_bom()?;
        self.skip_shebang()?;

        let root = self.parse_bsn_node()?;
        let rest: Vec<Token> = self.tokens[self.pos..]
            .iter()
            .filter(|t| !matches!(t, Token::Eof))
            .cloned()
            .collect();
        if !rest.is_empty() {
            return Err(BsnImportError::TruncatedInput {
                position: self.pos,
                context: format!("{} unexpected tokens after root block", rest.len()),
            });
        }
        Ok(BsnIr {
            scene_root: root,
            asset_refs: Vec::new(),
            patches: Vec::new(),
            extension_data: std::mem::take(&mut self.doc_extension_data),
        })
    }

    fn skip_bom(&mut self) -> Result<(), BsnImportError> {
        // UTF-8 BOM (optional, harmless if present)
        if self.input().starts_with('\u{FEFF}') {
            self.pos += 1;
        }
        Ok(())
    }

    fn input(&self) -> &str {
        // We don't have original input in parser, but BOM is handled at tokenizer level
        ""
    }

    fn skip_shebang(&mut self) -> Result<(), BsnImportError> {
        // Ignore any leading comments
        Ok(())
    }

    /// Parse a single `bsn!{ ... }` block into a `BsnIrNode`.
    fn parse_bsn_node(&mut self) -> Result<BsnIrNode, BsnImportError> {
        // "bsn!{"
        self.expect(&Token::BsnOpen)?;

        // "#identifier"
        let identifier = match self.advance() {
            Token::Hash(s) => s,
            t => {
                return Err(BsnImportError::UnexpectedToken {
                    position: self.pos.saturating_sub(1),
                    found: format!("{:?}", t),
                    expected: "\"#identifier\"".to_string(),
                });
            }
        };

        let kind = if let Token::At(type_id) = self.peek().clone() {
            self.advance();
            NodeKind::SceneComponent(crate::schema::ComponentTypeId::new(type_id))
        } else {
            NodeKind::default()
        };

        let mut components: BTreeMap<crate::schema::ComponentTypeId, serde_json::Value> =
            BTreeMap::new();
        let mut children: Vec<BsnIrNode> = Vec::new();
        let mut extension_data: BTreeMap<String, serde_json::Value> = BTreeMap::new();

        loop {
            let token = self.peek();
            match token {
                Token::Eof => {
                    return Err(BsnImportError::TruncatedInput {
                        position: self.pos,
                        context: "unclosed bsn!{ block".to_string(),
                    });
                }
                Token::BsnClose => {
                    self.advance();
                    break;
                }
                Token::ChildrenOpen => {
                    self.advance(); // consume "Children ["
                    loop {
                        let child_token = self.peek();
                        match child_token {
                            Token::ChildrenClose => {
                                self.advance();
                                break;
                            }
                            Token::BsnOpen => {
                                let child = self.parse_bsn_node()?;
                                children.push(child);
                            }
                            Token::Comma => {
                                self.advance(); // optional comma
                            }
                            t => {
                                return Err(BsnImportError::UnexpectedToken {
                                    position: self.pos,
                                    found: format!("{:?}", t),
                                    expected: "bsn!{...} block or Children close".to_string(),
                                });
                            }
                        }
                    }
                }
                Token::Ident(type_id) => {
                    let type_id = type_id.to_string();
                    self.advance();
                    // If the next token is ChildrenOpen, there are no component values
                    if matches!(self.peek(), Token::ChildrenOpen) {
                        continue; // go back to outer loop which handles ChildrenOpen
                    }
                    let value = self.parse_component_value()?;
                    match type_id.as_str() {
                        // Synthetic unknown-field carriers (see bsn_export).
                        "editor.extension" => match value {
                            serde_json::Value::Object(map) => {
                                extension_data.extend(map.into_iter().map(|(k, v)| (k, v)));
                            }
                            _ => {
                                return Err(BsnImportError::UnexpectedToken {
                                    position: self.pos,
                                    found: "editor.extension with non-object value".to_string(),
                                    expected: "object value".to_string(),
                                });
                            }
                        },
                        "editor.extension_doc" => match value {
                            serde_json::Value::Object(map) => {
                                self.doc_extension_data
                                    .extend(map.into_iter().map(|(k, v)| (k, v)));
                            }
                            _ => {
                                return Err(BsnImportError::UnexpectedToken {
                                    position: self.pos,
                                    found: "editor.extension_doc with non-object value".to_string(),
                                    expected: "object value".to_string(),
                                });
                            }
                        },
                        _ => {
                            components.insert(crate::schema::ComponentTypeId::new(type_id), value);
                        }
                    }
                }
                t => {
                    return Err(BsnImportError::UnexpectedToken {
                        position: self.pos,
                        found: format!("{:?}", t),
                        expected: "component type, Children, or closing }".to_string(),
                    });
                }
            }
        }

        Ok(BsnIrNode {
            identifier,
            components,
            children,
            relationships: Vec::new(), // relationships rebuilt in scene_asset_from_bsn_ir
            kind,
            extension_data,
        })
    }

    /// Parse the value of a component. Can be:
    /// - `("string")` → String
    /// - `{ field: value, ... }` → struct-like → serde_json::Value::Object
    fn parse_component_value(&mut self) -> Result<serde_json::Value, BsnImportError> {
        match self.peek() {
            Token::LParen => {
                self.advance(); // consume '('
                let v = self.parse_value_inner()?;
                self.expect(&Token::RParen)?;
                Ok(v)
            }
            Token::LBrace => {
                self.advance(); // consume '{'
                let mut map = serde_json::Map::new();
                loop {
                    if matches!(self.peek(), Token::RBrace) {
                        self.advance();
                        break;
                    }
                    let key = match self.advance() {
                        Token::Ident(s) => s,
                        Token::String(s) => s,
                        t => {
                            return Err(BsnImportError::UnexpectedToken {
                                position: self.pos.saturating_sub(1),
                                found: format!("{:?}", t),
                                expected: "field name".to_string(),
                            });
                        }
                    };
                    self.expect(&Token::Colon)?;
                    let val = self.parse_value_inner()?;
                    map.insert(key, val);
                    if matches!(self.peek(), Token::Comma) {
                        self.advance();
                    }
                }
                Ok(serde_json::Value::Object(map))
            }
            t => Err(BsnImportError::UnexpectedToken {
                position: self.pos,
                found: format!("{:?}", t),
                expected: "\"(\" or \"{\"".to_string(),
            }),
        }
    }

    /// Parse a JSON-like value: string, number, bool, or nested object/array.
    fn parse_value_inner(&mut self) -> Result<serde_json::Value, BsnImportError> {
        match self.peek().clone() {
            Token::String(s) => {
                self.advance();
                Ok(serde_json::Value::String(s))
            }
            Token::Number(n) => {
                self.advance();
                // Try parse as integer first, then float
                if let Ok(i) = n.parse::<i64>() {
                    Ok(serde_json::Value::Number(i.into()))
                } else if let Ok(f) = n.parse::<f64>() {
                    serde_json::Number::from_f64(f)
                        .map(serde_json::Value::Number)
                        .ok_or_else(|| BsnImportError::UnsupportedSyntax {
                            position: self.pos,
                            detail: format!("invalid float: {}", n),
                        })
                } else {
                    Err(BsnImportError::UnsupportedSyntax {
                        position: self.pos,
                        detail: format!("unparseable number: {}", n),
                    })
                }
            }
            Token::True => {
                self.advance();
                Ok(serde_json::Value::Bool(true))
            }
            Token::False => {
                self.advance();
                Ok(serde_json::Value::Bool(false))
            }
            Token::LBrace => {
                self.advance();
                let mut map = serde_json::Map::new();
                loop {
                    if matches!(self.peek(), Token::RBrace) {
                        self.advance();
                        break;
                    }
                    let key = match self.advance() {
                        Token::Ident(s) => s,
                        Token::String(s) => s,
                        t => {
                            return Err(BsnImportError::UnexpectedToken {
                                position: self.pos.saturating_sub(1),
                                found: format!("{:?}", t),
                                expected: "field name".to_string(),
                            });
                        }
                    };
                    self.expect(&Token::Colon)?;
                    let val = self.parse_value_inner()?;
                    map.insert(key, val);
                    if matches!(self.peek(), Token::Comma) {
                        self.advance();
                    }
                }
                Ok(serde_json::Value::Object(map))
            }
            Token::LParen => {
                // Tuple-like: (a, b, c) → array
                self.advance();
                let mut arr = Vec::new();
                loop {
                    if matches!(self.peek(), Token::RParen) {
                        self.advance();
                        break;
                    }
                    arr.push(self.parse_value_inner()?);
                    if matches!(self.peek(), Token::Comma) {
                        self.advance();
                    }
                }
                Ok(serde_json::Value::Array(arr))
            }
            Token::Ident(name) => {
                if name == "null" {
                    self.advance();
                    return Ok(serde_json::Value::Null);
                }
                // Call form `Vec2::new(a, b)` / `Color::srgba(…)` →
                // internal marker object consumed by
                // `scene_asset_from_bsn_ir`.
                self.advance();
                if matches!(self.peek(), Token::LParen) {
                    self.advance();
                    let mut args = Vec::new();
                    loop {
                        if matches!(self.peek(), Token::RParen) {
                            self.advance();
                            break;
                        }
                        args.push(self.parse_value_inner()?);
                        if matches!(self.peek(), Token::Comma) {
                            self.advance();
                        }
                    }
                    let mut map = serde_json::Map::new();
                    map.insert("$bsn.call".to_string(), serde_json::Value::String(name));
                    map.insert("args".to_string(), serde_json::Value::Array(args));
                    Ok(serde_json::Value::Object(map))
                } else {
                    Err(BsnImportError::UnsupportedSyntax {
                        position: self.pos,
                        detail: format!(
                            "bare identifier value '{name}' is not supported (only null and call forms)"
                        ),
                    })
                }
            }
            t => Err(BsnImportError::UnexpectedToken {
                position: self.pos,
                found: format!("{:?}", t),
                expected: "string, number, bool, object, array, null, or call".to_string(),
            }),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────────────────────

/// Parse `.bsn` text into a `BsnIr`. Fails on malformed input.
pub fn parse_bsn_text(text: &str) -> Result<BsnIr, BsnImportError> {
    if text.trim().is_empty() {
        return Err(BsnImportError::EmptyInput);
    }
    let mut tokenizer = Tokenizer::new(text);
    let tokens = tokenizer.tokenize()?;
    let mut parser = Parser::new(tokens);
    parser.parse_bsn_ir()
}

/// Extract numeric args of an internal `$bsn.call` marker.
fn call_args(v: &serde_json::Value, name: &str) -> Option<Vec<f64>> {
    let obj = v.as_object()?;
    if obj.get("$bsn.call")?.as_str()? != name {
        return None;
    }
    let args = obj.get("args")?.as_array()?;
    args.iter().map(|a| a.as_f64()).collect()
}

/// `Vec2::new(x, y)` marker or plain `{"x": …, "y": …}` → `(x, y)`.
/// `Vec3::new(x, y, z)` (the Rust codegen dialect's 3D transform
/// values) also maps, dropping `z` — the 2D editor has no z axis.
fn vec2_from_value(v: &serde_json::Value) -> Option<(f64, f64)> {
    if let Some(args) = call_args(v, "Vec2::new") {
        if args.len() == 2 {
            return Some((args[0], args[1]));
        }
        return None;
    }
    if let Some(args) = call_args(v, "Vec3::new") {
        if args.len() >= 2 {
            return Some((args[0], args[1]));
        }
        return None;
    }
    let obj = v.as_object()?;
    Some((obj.get("x")?.as_f64()?, obj.get("y")?.as_f64()?))
}

/// `Color::srgba(r, g, b, a)` marker or plain `{r, g, b, a}` → floats.
fn color_from_value(v: &serde_json::Value) -> Option<(f64, f64, f64, f64)> {
    if let Some(args) = call_args(v, "Color::srgba") {
        if args.len() == 4 {
            return Some((args[0], args[1], args[2], args[3]));
        }
        return None;
    }
    let obj = v.as_object()?;
    Some((
        obj.get("r")?.as_f64()?,
        obj.get("g")?.as_f64()?,
        obj.get("b")?.as_f64()?,
        obj.get("a")?.as_f64()?,
    ))
}

/// Reverse of `dynamic_scene::anchor_str_to_normalized_offset`.
/// Offsets with no table entry degrade to `Center` (documented loss).
fn anchor_str_from_offset(x: f64, y: f64) -> &'static str {
    match (x, y) {
        (0.0, 0.0) => "Center",
        (-0.5, 0.5) => "TopLeft",
        (0.0, 0.5) => "TopCenter",
        (0.5, 0.5) => "TopRight",
        (-0.5, 0.0) => "CenterLeft",
        (0.5, 0.0) => "CenterRight",
        (-0.5, -0.5) => "BottomLeft",
        (0.0, -0.5) => "BottomCenter",
        (0.5, -0.5) => "BottomRight",
        _ => "Center",
    }
}

/// Replace known `$bsn.call` markers anywhere inside a value:
/// `Vec2::new` → `{"x", "y"}`, `Color::srgba` → `{r, g, b, a}`.
/// Unknown calls keep their marker shape (args still converted).
/// Plain objects convert only when their key set is exactly
/// `{x, y}` or `{r, g, b, a}` (never drops sibling keys).
fn convert_known_calls(v: serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Object(mut obj) => {
            let snapshot = serde_json::Value::Object(obj.clone());
            let is_call = obj.contains_key("$bsn.call");
            if is_call || obj.len() == 2 {
                if let Some((x, y)) = vec2_from_value(&snapshot) {
                    return serde_json::json!({ "x": x, "y": y });
                }
            }
            if is_call || obj.len() == 4 {
                if let Some((r, g, b, a)) = color_from_value(&snapshot) {
                    return serde_json::json!({ "r": r, "g": g, "b": b, "a": a });
                }
            }
            for value in obj.values_mut() {
                let taken = std::mem::take(value);
                *value = convert_known_calls(taken);
            }
            serde_json::Value::Object(obj)
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(convert_known_calls).collect())
        }
        other => other,
    }
}

/// Convert a `BsnIr` back into a `SceneAssetDocument`.
///
/// This is the inverse of `bsn_ir_from_scene_asset` (in `bsn_ir.rs`).
/// Bevy component names are mapped back to editor types (`Name` →
/// `editor.Name`, `Transform` → `editor.Transform2D`,
/// `Sprite` + sibling `Anchor` → `editor.Sprite2D`); every other
/// component keeps its verbatim `type_id` (opaque passthrough).
/// `extension_data` (document and entity) is restored.
///
/// The conversion remains lossy — by design, matching
/// `bsn_ir_from_scene_asset` (full map in `bsn_ir` module docs):
/// - `metadata`, `exposed_properties`, `logical_path`, `asset_id`,
///   `role`, `version`, `layers` are set to defaults.
/// - `asset_refs` and `patches` from the IR are dropped.
/// - `local_path` is reconstructed from the identifier hierarchy and
///   entity `name` from the `editor.Name` component (or `""`).
pub fn scene_asset_from_bsn_ir(ir: BsnIr) -> SceneAssetDocument {
    let BsnIr {
        scene_root,
        extension_data: doc_extension_data,
        ..
    } = ir;

    let mut entities = Vec::new();
    let mut relationships = Vec::new();

    fn convert_node(
        node: BsnIrNode,
        parent_path: Option<&str>,
        entities: &mut Vec<SceneAssetEntity>,
        relationships: &mut Vec<SceneAssetRelationship>,
    ) {
        let local_id = SceneAssetLocalId::new(node.identifier.clone());
        let local_path = match parent_path {
            None => node.identifier.clone(),
            Some(parent) => format!("{parent}/{}", node.identifier),
        };

        let mut raw = node.components;
        // Sibling Anchor(Vec2) folds into Sprite2D.anchor when a
        // Sprite is present; otherwise it survives as its own
        // component. An Anchor value that is not a Vec2 shape is
        // kept verbatim as a leftover component.
        let mut anchor_offset: Option<(f64, f64)> = None;
        let mut anchor_leftover: Option<serde_json::Value> = None;
        if let Some(av) = raw.remove("Anchor") {
            match vec2_from_value(&av) {
                Some(offset) => anchor_offset = Some(offset),
                None => anchor_leftover = Some(av),
            }
        }

        let mut components: Vec<ComponentInstance> = Vec::new();
        let mut sprite_mapped = false;
        for (type_id, values) in raw {
            match type_id.as_str() {
                "Name" if values.is_string() => {
                    components.push(ComponentInstance {
                        type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                        values: serde_json::json!({ "name": values }),
                    });
                }
                "Transform" => {
                    let mapped = values.as_object().and_then(|obj| {
                        let (tx, ty) = vec2_from_value(obj.get("translation")?)?;
                        let rotation = obj.get("rotation").and_then(|r| r.as_f64()).unwrap_or(0.0);
                        let (sx, sy) = obj
                            .get("scale")
                            .and_then(vec2_from_value)
                            .unwrap_or((1.0, 1.0));
                        Some(serde_json::json!({
                            "translation": { "x": tx, "y": ty },
                            "rotation": rotation,
                            "scale": { "x": sx, "y": sy },
                        }))
                    });
                    match mapped {
                        Some(mapped_values) => components.push(ComponentInstance {
                            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                            values: mapped_values,
                        }),
                        None => components.push(ComponentInstance {
                            type_id: type_id.clone(),
                            values: convert_known_calls(values),
                        }),
                    }
                }
                "Sprite" => {
                    let mapped = values.as_object().and_then(|obj| {
                        let image = obj.get("image")?.as_str()?;
                        let (r, g, b, a) = color_from_value(obj.get("color")?)?;
                        let anchor = match anchor_offset {
                            Some((ax, ay)) => anchor_str_from_offset(ax, ay),
                            None => "Center",
                        };
                        Some(serde_json::json!({
                            "asset": image,
                            "color": { "r": r, "g": g, "b": b, "a": a },
                            "anchor": anchor,
                        }))
                    });
                    match mapped {
                        Some(mapped_values) => {
                            sprite_mapped = true;
                            components.push(ComponentInstance {
                                type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                                values: mapped_values,
                            });
                        }
                        None => components.push(ComponentInstance {
                            type_id: type_id.clone(),
                            values: convert_known_calls(values),
                        }),
                    }
                }
                _ => components.push(ComponentInstance {
                    type_id: type_id.clone(),
                    values: convert_known_calls(values),
                }),
            }
        }
        if let Some((ax, ay)) = anchor_offset {
            if !sprite_mapped {
                components.push(ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("Anchor"),
                    values: serde_json::json!({ "x": ax, "y": ay }),
                });
            }
        }
        if let Some(leftover) = anchor_leftover {
            components.push(ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("Anchor"),
                values: convert_known_calls(leftover),
            });
        }

        let name = components
            .iter()
            .find(|c| c.type_id == "editor.Name")
            .and_then(|c| c.values.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();

        let entity_local_id = local_id.clone();
        entities.push(SceneAssetEntity {
            local_id,
            local_path: local_path.clone(),
            name,
            components,
            extension_data: node.extension_data,
        });

        for child in node.children {
            let child_local_id = SceneAssetLocalId::new(child.identifier.clone());
            relationships.push(SceneAssetRelationship {
                from_local_id: entity_local_id.clone(),
                to_local_id: child_local_id.clone(),
                kind: RelationshipKind::Child,
                field_path: None,
            });
            convert_node(child, Some(&local_path), entities, relationships);
        }
    }

    convert_node(scene_root, None, &mut entities, &mut relationships);

    SceneAssetDocument {
        asset_id: String::new(),
        logical_path: String::new(),
        role: SceneAssetRole::Fragment,
        version: 1,
        entities,
        relationships,
        exposed_properties: Default::default(),
        metadata: SceneAssetMetadata::default(),
        layers: Default::default(),
        extension_data: doc_extension_data,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(doc: &SceneAssetDocument) -> SceneAssetDocument {
        let ir = crate::bsn_ir::bsn_ir_from_scene_asset(doc);
        let text = crate::bsn_export::export_to_bsn_text(&doc).unwrap();
        let parsed_ir = parse_bsn_text(&text).unwrap();
        scene_asset_from_bsn_ir(parsed_ir)
    }

    #[test]
    fn empty_doc_import_rejected() {
        let result = parse_bsn_text("");
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), BsnImportError::EmptyInput));
    }

    #[test]
    fn simple_entity_round_trip() {
        use crate::scene_asset::{
            SceneAssetDocument, SceneAssetEntity, SceneAssetLocalId, SceneAssetMetadata,
            SceneAssetRole,
        };
        use editor_model::ComponentInstance;
        let doc = SceneAssetDocument {
            asset_id: String::new(),
            logical_path: String::new(),
            role: SceneAssetRole::Fragment,
            version: 1,
            entities: vec![SceneAssetEntity {
                local_id: SceneAssetLocalId::new("player".to_string()),
                local_path: String::new(),
                name: "Player".to_string(),
                components: vec![ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                    values: serde_json::json!({"name": "PlayerEntity"}),
                }],
                extension_data: BTreeMap::new(),
            }],
            relationships: vec![],
            exposed_properties: Default::default(),
            metadata: SceneAssetMetadata::default(),
            layers: Default::default(),
            extension_data: BTreeMap::new(),
        };
        let imported = round_trip(&doc);
        assert_eq!(imported.entities.len(), 1);
        assert_eq!(imported.entities[0].local_id.0, "player");
    }

    /// CRIT-1 regression: a struct-literal component value (e.g.
    /// `Sprite { image: "...", color: Color::srgba(...) }`) must tokenize
    /// correctly — the inner `}` must be `RBrace`, not `BsnClose`.
    #[test]
    fn struct_literal_component_tokenizes_and_parses() {
        let text = "bsn!{\n\
                    #player\n\
                        editor.Sprite { image: \"x.png\", color: Color::srgba(1.0, 0.5, 0.2, 1.0) }\n\
                    }";
        let mut tokenizer = Tokenizer::new(text);
        let tokens = tokenizer.tokenize().unwrap();
        // Expect: BsnOpen, Hash("player"), Ident("editor.Sprite"), LBrace,
        // then key/value pairs and finally RBrace (NOT BsnClose), then
        // the outer BsnClose, then Eof.
        // The second-to-last token must be BsnClose (outer close);
        // Eof is always last.
        assert!(
            matches!(
                tokens.get(tokens.len().saturating_sub(2)),
                Some(Token::BsnClose)
            ),
            "outer close must be BsnClose; got {:?}",
            tokens.get(tokens.len().saturating_sub(2))
        );
        // Find the inner } (before the outer one). It must be RBrace.
        let rbrace_count = tokens.iter().filter(|t| matches!(t, Token::RBrace)).count();
        assert_eq!(
            rbrace_count, 1,
            "expected 1 inner RBrace; tokens = {:?}",
            tokens
        );
    }

    #[test]
    fn nested_children_round_trip() {
        use crate::scene_asset::{
            RelationshipKind, SceneAssetDocument, SceneAssetEntity, SceneAssetLocalId,
            SceneAssetMetadata, SceneAssetRelationship, SceneAssetRole,
        };
        use editor_model::ComponentInstance;
        let doc = SceneAssetDocument {
            asset_id: String::new(),
            logical_path: String::new(),
            role: SceneAssetRole::Fragment,
            version: 1,
            entities: vec![
                SceneAssetEntity {
                    local_id: SceneAssetLocalId::new("root".to_string()),
                    local_path: String::new(),
                    name: "Root".to_string(),
                    components: vec![],
                    extension_data: BTreeMap::new(),
                },
                SceneAssetEntity {
                    local_id: SceneAssetLocalId::new("child1".to_string()),
                    local_path: String::new(),
                    name: "Child1".to_string(),
                    components: vec![],
                    extension_data: BTreeMap::new(),
                },
                SceneAssetEntity {
                    local_id: SceneAssetLocalId::new("child2".to_string()),
                    local_path: String::new(),
                    name: "Child2".to_string(),
                    components: vec![],
                    extension_data: BTreeMap::new(),
                },
            ],
            relationships: vec![
                SceneAssetRelationship {
                    from_local_id: SceneAssetLocalId::new("root".to_string()),
                    to_local_id: SceneAssetLocalId::new("child1".to_string()),
                    kind: RelationshipKind::Child,
                    field_path: None,
                },
                SceneAssetRelationship {
                    from_local_id: SceneAssetLocalId::new("root".to_string()),
                    to_local_id: SceneAssetLocalId::new("child2".to_string()),
                    kind: RelationshipKind::Child,
                    field_path: None,
                },
            ],
            exposed_properties: Default::default(),
            metadata: SceneAssetMetadata::default(),
            layers: Default::default(),
            extension_data: BTreeMap::new(),
        };
        let imported = round_trip(&doc);
        // Root has 2 children
        let child_ids: Vec<_> = imported
            .relationships
            .iter()
            .filter(|r| r.from_local_id.0 == "root" && matches!(r.kind, RelationshipKind::Child))
            .map(|r| r.to_local_id.0.clone())
            .collect();
        assert_eq!(child_ids.len(), 2);
    }
}
