use super::{Block, DocumentIndex};

// document_graphics::tikz::MAX_SOURCE includes both definitions and the picture.
const MAX_INPUT_BYTES: usize = 512 * 1024;

impl DocumentIndex {
    /// Prepare a standalone worker input without changing the figure's source or spans.
    pub fn tikz_source(&self, picture: &Block) -> Result<String, &'static str> {
        let Some(latex) = &self.latex else {
            return Ok(picture.text.clone());
        };
        let offset = picture.source.start;
        let prefix = latex
            .source
            .get(..offset)
            .ok_or("Invalid TikZ source range")?;
        let budget = MAX_INPUT_BYTES
            .checked_sub(picture.text.len())
            .ok_or("Oversized TikZ picture")?;
        let mut input = latex
            .index
            .macro_context(offset)
            .source_with_definitions("", budget)
            .ok_or("Incomplete or oversized LaTeX macro context")?;
        append_colors(prefix, &mut input, budget)?;
        input.push_str(&picture.text);
        Ok(input)
    }
}

// latex-reader consumes \definecolor without adding it to the macro context.
// Replay only top-level literal declarations from the expanded preamble. Skip
// comments, escaped delimiters and groups (in particular, macro bodies).
fn append_colors(prefix: &str, input: &mut String, budget: usize) -> Result<(), &'static str> {
    let mut depth = 0usize;
    let mut chars = prefix.chars();
    while let Some(c) = chars.next() {
        match c {
            '%' => {
                chars.by_ref().find(|&c| c == '\n');
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '\\' => {
                let rest = chars.as_str();
                chars.next(); // consume escaped backslashes, braces and percent signs
                if depth != 0 {
                    continue;
                }
                if let Some(mut args) = rest.strip_prefix("begin")
                    && literal_group(&mut args).is_some()
                {
                    break;
                }
                if let Some(command) = color_definition(rest) {
                    if input.len() + command.len() + 2 > budget {
                        return Err("Oversized TikZ color definitions");
                    }
                    input.push('\\');
                    input.push_str(command);
                    input.push('\n');
                    chars = rest[command.len()..].chars();
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn color_definition(command: &str) -> Option<&str> {
    let mut args = command.strip_prefix("definecolor")?;
    let name = literal_group(&mut args)?;
    let model = literal_group(&mut args)?;
    let value = literal_group(&mut args)?;
    // The worker rejects the entire picture on a warning, even if it never
    // uses the color. Only forward models supported by tikra.
    if name.is_empty()
        || value.is_empty()
        || !matches!(
            model,
            "HTML" | "rgb" | "RGB" | "cmy" | "cmyk" | "gray" | "Gray" | "hsb"
        )
    {
        return None;
    }
    Some(&command[..command.len() - args.len()])
}

fn literal_group<'a>(args: &mut &'a str) -> Option<&'a str> {
    let body = args.trim_start().strip_prefix('{')?;
    let end = body.find(['{', '}', '%', '\\'])?;
    *args = body[end..].strip_prefix('}')?;
    Some(body[..end].trim())
}
