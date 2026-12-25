use serde_json::{json, Map, Value};
use unicode_segmentation::UnicodeSegmentation;
use wox_plugin::{
    export_wox_plugin, Context, CopyParams, InvokePluginToolHandlerOption,
    InvokePluginToolHandlerResult, PluginResult, Query, QueryResponse, QueryResult,
    QueryResultTail, QueryType, ShowToastMsgOption, WoxApi, WoxImage, WoxPlugin, WoxPreview,
    WoxPreviewTag,
};

const RESULT_ICON_SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='48' height='48' viewBox='0 0 48 48'><rect width='48' height='48' rx='12' fill='#2563eb'/><path d='M11 13h3v22h-3zM34 13h3v22h-3z' fill='#bfdbfe'/><path d='M20 17h9M20 24h8M20 31h10' fill='none' stroke='#fff' stroke-width='3' stroke-linecap='round'/></svg>";
const COPY_ICON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="var(--wox-theme-icon-color)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/></svg>"#;

/// Text statistics produced by `analyze_text`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TextStats {
    word_count: usize,
    character_count: usize,
    character_count_without_spaces: usize,
    line_count: usize,
    paragraph_count: usize,
}

impl TextStats {
    /// Serializes the stats with the camelCase keys used by the plugin tool output.
    fn to_output(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("wordCount".into(), json!(self.word_count));
        out.insert("characterCount".into(), json!(self.character_count));
        out.insert(
            "characterCountWithoutSpaces".into(),
            json!(self.character_count_without_spaces),
        );
        out.insert("lineCount".into(), json!(self.line_count));
        out.insert("paragraphCount".into(), json!(self.paragraph_count));
        out
    }
}

/// Counts paragraphs: blocks of text separated by a whitespace run holding at least two newlines.
fn count_paragraphs(text: &str) -> usize {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let mut paragraphs = 1;
    let mut newlines_in_run = 0;
    for ch in trimmed.chars() {
        if ch == '\n' {
            newlines_in_run += 1;
        } else if !ch.is_whitespace() {
            if newlines_in_run >= 2 {
                paragraphs += 1;
            }
            newlines_in_run = 0;
        }
    }
    paragraphs
}

/// Computes word, grapheme, line and paragraph counts for the text.
fn analyze_text(text: &str) -> TextStats {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    TextStats {
        word_count: text.unicode_words().count(),
        character_count: graphemes.len(),
        character_count_without_spaces: graphemes
            .iter()
            .filter(|g| !g.chars().any(char::is_whitespace))
            .count(),
        line_count: if text.is_empty() {
            0
        } else {
            normalized.split('\n').count()
        },
        paragraph_count: count_paragraphs(text),
    }
}

/// Replaces the first `%s` placeholder in a translated template.
fn fill_template(template: &str, value: impl std::fmt::Display) -> String {
    template.replacen("%s", &value.to_string(), 1)
}

fn format_label(ctx: &Context, api: &WoxApi, key: &str, value: usize) -> String {
    fill_template(&api.get_translation(ctx, key), value)
}

fn result_icon() -> WoxImage {
    WoxImage::svg(RESULT_ICON_SVG)
}

/// Picks the text to analyze; `None` means a selection query without usable text.
fn extract_text(query: &Query) -> Option<String> {
    if query.query_type == QueryType::Selection {
        let selection = &query.selection;
        if selection.selection_type != "text" || selection.text.trim().is_empty() {
            return None;
        }
        return Some(selection.text.clone());
    }
    Some(query.search.clone())
}

#[derive(Default)]
struct WordCountPlugin;

impl WoxPlugin for WordCountPlugin {
    fn query(&mut self, ctx: &Context, api: &WoxApi, query: Query) -> PluginResult<QueryResponse> {
        let is_selection = query.query_type == QueryType::Selection;
        let text = match extract_text(&query) {
            Some(text) => text,
            None => return Ok(QueryResponse::from_results(vec![])),
        };

        if text.trim().is_empty() {
            return Ok(QueryResponse::from_results(vec![QueryResult::new(
                "i18n:usage_title",
            )
            .with_subtitle("i18n:usage_subtitle")
            .with_icon(result_icon())
            .with_score(100)]));
        }

        let stats = analyze_text(&text);
        let word_label = format_label(
            ctx,
            api,
            if stats.word_count == 1 { "word" } else { "words" },
            stats.word_count,
        );
        let characters_label = format_label(ctx, api, "characters", stats.character_count);
        let lines_label = format_label(ctx, api, "lines", stats.line_count);
        let paragraphs_label = format_label(ctx, api, "paragraphs", stats.paragraph_count);
        let copied_label = api.get_translation(ctx, "copied");
        let summary = [
            word_label.as_str(),
            characters_label.as_str(),
            lines_label.as_str(),
            paragraphs_label.as_str(),
        ]
        .join(" · ");

        let copy_action = api
            .action(ctx, "i18n:copy_stats", move |act_ctx, act_api, _| {
                act_api.copy(act_ctx, CopyParams::text(&summary));
                let _ = act_api.show_toast_msg(act_ctx, ShowToastMsgOption::new(&copied_label));
            })
            .with_default(true)
            .with_icon(WoxImage::svg(COPY_ICON_SVG));

        let mut result = QueryResult::new("i18n:result_title")
            .with_id("word-count")
            .with_subtitle(format!("{word_label} · {characters_label}"))
            .with_icon(result_icon())
            .with_score(100)
            .with_actions(vec![copy_action]);

        if is_selection {
            // Selection queries show the selected text with the stats as tags.
            let tags = [word_label, characters_label, lines_label, paragraphs_label]
                .into_iter()
                .map(|label| {
                    let mut tag = WoxPreviewTag::default();
                    tag.label = label;
                    tag
                })
                .collect();
            result = result.with_preview(WoxPreview::text(text).with_tags(tags));
        } else {
            result = result.with_tails(vec![
                QueryResultTail::text(lines_label),
                QueryResultTail::text(paragraphs_label),
            ]);
        }

        Ok(QueryResponse::from_results(vec![result]))
    }

    fn on_manifest_tool(
        &mut self,
        _ctx: &Context,
        _api: &WoxApi,
        handler: &str,
        option: InvokePluginToolHandlerOption,
    ) -> InvokePluginToolHandlerResult {
        match handler {
            "count_text" => match option.arguments.get("text").and_then(Value::as_str) {
                Some(text) => InvokePluginToolHandlerResult::ok(analyze_text(text).to_output()),
                None => InvokePluginToolHandlerResult::err(
                    "INVALID_ARGUMENT",
                    "argument `text` must be a string",
                ),
            },
            _ => InvokePluginToolHandlerResult::err(
                "TOOL_NOT_FOUND",
                format!("unhandled manifest tool handler: {handler}"),
            ),
        }
    }
}

export_wox_plugin!(WordCountPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_basic_english_text() {
        let s = analyze_text("Hello world, this is a test.");
        assert_eq!(s.word_count, 6);
        assert_eq!(s.character_count, 28);
        assert_eq!(s.character_count_without_spaces, 23);
        assert_eq!(s.line_count, 1);
        assert_eq!(s.paragraph_count, 1);
    }

    #[test]
    fn counts_lines_and_paragraphs() {
        let s = analyze_text("one\r\ntwo\r\n\r\nthree\n \nfour");
        assert_eq!(s.line_count, 6);
        assert_eq!(s.paragraph_count, 3);
        assert_eq!(count_paragraphs("a\nb\nc"), 1);
        assert_eq!(count_paragraphs("  \n\n "), 0);
    }

    #[test]
    fn empty_text_has_zero_counts() {
        let s = analyze_text("");
        assert_eq!(s.word_count, 0);
        assert_eq!(s.character_count, 0);
        assert_eq!(s.line_count, 0);
        assert_eq!(s.paragraph_count, 0);
    }

    #[test]
    fn counts_graphemes_not_code_points() {
        let s = analyze_text("e\u{301}👨‍👩‍👧 a");
        assert_eq!(s.character_count, 4);
        assert_eq!(s.character_count_without_spaces, 3);
    }

    #[test]
    fn counts_cjk_words() {
        assert_eq!(analyze_text("你好").word_count, 2);
    }

    #[test]
    fn fills_template() {
        assert_eq!(fill_template("%s words", 3), "3 words");
        assert_eq!(fill_template("%s 个词", 1), "1 个词");
    }

    #[test]
    fn extracts_text_by_query_type() {
        let mut q = Query::default();
        q.search = "abc".into();
        assert_eq!(extract_text(&q).as_deref(), Some("abc"));

        q.query_type = QueryType::Selection;
        q.selection.selection_type = "text".into();
        q.selection.text = "  ".into();
        assert!(extract_text(&q).is_none());
        q.selection.text = "picked".into();
        assert_eq!(extract_text(&q).as_deref(), Some("picked"));
        q.selection.selection_type = "file".into();
        assert!(extract_text(&q).is_none());
    }

    #[test]
    fn tool_handler_returns_stats_and_errors() {
        let mut plugin = WordCountPlugin;
        let ctx = Context::default();
        let api = WoxApi;
        let mut option = InvokePluginToolHandlerOption::default();
        option.arguments.insert("text".into(), json!("a b\n\nc"));
        let res = plugin.on_manifest_tool(&ctx, &api, "count_text", option.clone());
        let out = res.output.expect("output");
        assert_eq!(out["wordCount"], json!(3));
        assert_eq!(out["paragraphCount"], json!(2));
        assert_eq!(out["lineCount"], json!(3));

        let bad = plugin.on_manifest_tool(&ctx, &api, "count_text", Default::default());
        assert!(bad.error.is_some());
        let unknown = plugin.on_manifest_tool(&ctx, &api, "nope", option);
        assert_eq!(unknown.error.unwrap().code, "TOOL_NOT_FOUND");
    }
}
