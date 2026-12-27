package dev.nyx.android.diff

/** A stretch of text between two marks. [escapes] means a backslash keeps the next letter from ending it. */
class Stretch(
    val open: String,
    val close: String,
    val token: Token,
    val lines: Boolean = false,
    val escapes: Boolean = false,
)

/** As much of a language as is needed to colour it. */
enum class Language(
    val keywords: Set<String>,
    val comments: List<String>,
    /** Longer marks come before their beginnings: three quotes before one. */
    val stretches: List<Stretch>,
    /** A name before a bracket is a call. */
    val calls: Boolean = true,
) {
    Rust(
        words(
            "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match " +
                "mod move mut pub ref return self Self static struct super trait true type unsafe use where while",
        ),
        listOf("//"),
        listOf(BlockComment, Quotes),
    ),
    Script(
        words(
            "abstract any as async await boolean break case catch class const continue debugger default delete do " +
                "else enum export extends false finally for from function if implements import in instanceof " +
                "interface keyof let new null number of private protected public readonly return satisfies static " +
                "string super switch this throw true try type typeof undefined var void while yield",
        ),
        listOf("//"),
        listOf(BlockComment, Quotes, Apostrophes, Stretch("`", "`", Token.Text, lines = true, escapes = true)),
    ),
    Kotlin(
        words(
            "abstract as break by catch class companion const constructor continue data do else enum false final " +
                "finally for fun if import in infix init inline interface internal is lateinit null object open " +
                "operator out override package private protected public return sealed super suspend tailrec this " +
                "throw true try typealias val value var vararg when where while",
        ),
        listOf("//"),
        listOf(BlockComment, Stretch("\"\"\"", "\"\"\"", Token.Text, lines = true), Quotes, Apostrophes),
    ),
    Python(
        words(
            "and as assert async await break class continue def del elif else except False finally for from global " +
                "if import in is lambda match None nonlocal not or pass raise return self True try while with yield",
        ),
        listOf("#"),
        listOf(
            Stretch("\"\"\"", "\"\"\"", Token.Text, lines = true, escapes = true),
            Stretch("'''", "'''", Token.Text, lines = true, escapes = true),
            Quotes,
            Apostrophes,
        ),
    ),
    Go(
        words(
            "any bool break byte case chan const continue default defer else error fallthrough false for func go " +
                "goto if import int interface map nil package range return rune select string struct switch true " +
                "type uint var",
        ),
        listOf("//"),
        listOf(BlockComment, Quotes, Apostrophes, Stretch("`", "`", Token.Text, lines = true)),
    ),
    Json(words("true false null"), emptyList(), listOf(Quotes), calls = false),
    Toml(
        words("true false"),
        listOf("#"),
        listOf(
            Stretch("\"\"\"", "\"\"\"", Token.Text, lines = true, escapes = true),
            Stretch("'''", "'''", Token.Text, lines = true),
            Quotes,
            Stretch("'", "'", Token.Text),
        ),
        calls = false,
    ),
    Shell(
        words(
            "case do done echo elif else esac exit export fi for function if in local readonly return set shift " +
                "source then trap unset until while",
        ),
        listOf("#"),
        listOf(Quotes, Stretch("'", "'", Token.Text)),
        calls = false,
    ),
    Markdown(emptySet(), emptyList(), emptyList(), calls = false),
}

private val BlockComment = Stretch("/*", "*/", Token.Comment, lines = true)
private val Quotes = Stretch("\"", "\"", Token.Text, escapes = true)
private val Apostrophes = Stretch("'", "'", Token.Text, escapes = true)

private fun words(list: String): Set<String> = list.split(' ').toSet()

/** The language of a file by its name, or null when it stays without colours. */
fun languageOf(path: String): Language? {
    val name = path.substringAfterLast('/')
    return when (name.substringAfterLast('.', "").lowercase()) {
        "rs" -> Language.Rust
        "ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts" -> Language.Script
        "kt", "kts" -> Language.Kotlin
        "py", "pyi" -> Language.Python
        "go" -> Language.Go
        "json", "jsonc", "json5" -> Language.Json
        "toml" -> Language.Toml
        "sh", "bash", "zsh" -> Language.Shell
        "md", "markdown" -> Language.Markdown
        else -> when (name) {
            "Cargo.lock" -> Language.Toml
            ".bashrc", ".zshrc", ".profile", ".envrc" -> Language.Shell
            else -> null
        }
    }
}
