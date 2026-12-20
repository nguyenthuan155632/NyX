//! Language detection: which syntax and which comment tokens a file uses.

use std::path::Path;

/// A language the editor knows about.
#[derive(Debug)]
pub struct Language {
    /// Shown to the user: "Rust", "TypeScript", "Plain Text".
    pub name: &'static str,
    /// Syntax name in two-face's extra set; None means no highlighting.
    pub syntax: Option<&'static str>,
    pub line_comment: Option<&'static str>,
    pub block_comment: Option<(&'static str, &'static str)>,
    /// Extensions, lower case, without the dot. Compound ones ("blade.php") are allowed.
    pub exts: &'static [&'static str],
    /// Exact file names. A trailing `*` matches any rest ("Dockerfile.*").
    pub files: &'static [&'static str],
    /// Interpreter names for `#!` lines, without version digits ("python", not "python3").
    pub interpreters: &'static [&'static str],
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Language {}

pub static PLAIN: Language = Language {
    name: "Plain Text",
    syntax: None,
    line_comment: None,
    block_comment: None,
    exts: &[],
    files: &[],
    interpreters: &[],
};

const C_BLOCK: Option<(&str, &str)> = Some(("/*", "*/"));
const XML_BLOCK: Option<(&str, &str)> = Some(("<!--", "-->"));

/// Shorthand for table rows.
const fn lang(
    name: &'static str,
    syntax: &'static str,
    line_comment: Option<&'static str>,
    block_comment: Option<(&'static str, &'static str)>,
    exts: &'static [&'static str],
    files: &'static [&'static str],
    interpreters: &'static [&'static str],
) -> Language {
    Language {
        name,
        syntax: Some(syntax),
        line_comment,
        block_comment,
        exts,
        files,
        interpreters,
    }
}

/// Every known language. Earlier rows win when two claim the same extension or name.
pub static LANGUAGES: &[Language] = &[
    lang("Rust", "Rust", Some("//"), C_BLOCK, &["rs"], &[], &[]),
    lang(
        "Python",
        "Python",
        Some("#"),
        None,
        &[
            "py", "pyw", "pyi", "py3", "pyx", "pxd", "gyp", "gypi", "bzl", "bazel",
        ],
        &[
            "SConstruct",
            "SConscript",
            "Snakefile",
            "BUILD",
            "WORKSPACE",
            "Tiltfile",
        ],
        &["python", "pypy", "uv"],
    ),
    lang(
        "JavaScript",
        "JavaScript",
        Some("//"),
        C_BLOCK,
        &["js", "mjs", "cjs"],
        &[],
        &["node", "nodejs", "bun", "qjs"],
    ),
    // The JS grammar has no JSX; the TSX one reads plain JSX fine.
    lang(
        "JavaScript JSX",
        "TypeScriptReact",
        Some("//"),
        C_BLOCK,
        &["jsx"],
        &[],
        &[],
    ),
    lang(
        "TypeScript",
        "TypeScript",
        Some("//"),
        C_BLOCK,
        &["ts", "mts", "cts"],
        &[],
        &["deno", "ts-node", "tsx"],
    ),
    lang(
        "TSX",
        "TypeScriptReact",
        Some("//"),
        C_BLOCK,
        &["tsx"],
        &[],
        &[],
    ),
    lang("Go", "Go", Some("//"), C_BLOCK, &["go"], &[], &[]),
    lang("C", "C", Some("//"), C_BLOCK, &["c"], &[], &[]),
    lang(
        "C++",
        "C++",
        Some("//"),
        C_BLOCK,
        &[
            "cpp", "cc", "cxx", "c++", "cp", "h", "hh", "hpp", "hxx", "h++", "inl", "ipp", "tpp",
            "ixx", "cppm",
        ],
        &[],
        &[],
    ),
    lang(
        "Objective-C",
        "Objective-C",
        Some("//"),
        C_BLOCK,
        &["m"],
        &[],
        &[],
    ),
    lang(
        "Objective-C++",
        "Objective-C++",
        Some("//"),
        C_BLOCK,
        &["mm"],
        &[],
        &[],
    ),
    lang("C#", "C#", Some("//"), C_BLOCK, &["cs", "csx"], &[], &[]),
    lang(
        "Java",
        "Java",
        Some("//"),
        C_BLOCK,
        &["java", "bsh"],
        &[],
        &[],
    ),
    lang(
        "Kotlin",
        "Kotlin",
        Some("//"),
        C_BLOCK,
        &["kt", "kts"],
        &[],
        &[],
    ),
    lang(
        "Scala",
        "Scala",
        Some("//"),
        C_BLOCK,
        &["scala", "sbt", "sc"],
        &[],
        &["scala"],
    ),
    lang(
        "Groovy",
        "Groovy",
        Some("//"),
        C_BLOCK,
        &["groovy", "gvy", "gradle"],
        &["Jenkinsfile"],
        &["groovy"],
    ),
    lang(
        "Swift",
        "Swift",
        Some("//"),
        C_BLOCK,
        &["swift"],
        &[],
        &["swift"],
    ),
    lang("Dart", "Dart", Some("//"), C_BLOCK, &["dart"], &[], &[]),
    lang("Zig", "Zig", Some("//"), None, &["zig", "zon"], &[], &[]),
    lang("D", "D", Some("//"), C_BLOCK, &["d", "di"], &[], &[]),
    lang(
        "Solidity",
        "Solidity",
        Some("//"),
        C_BLOCK,
        &["sol"],
        &[],
        &[],
    ),
    lang(
        "Ruby",
        "Ruby",
        Some("#"),
        None,
        &[
            "rb", "rake", "gemspec", "podspec", "ru", "rbw", "jbuilder", "thor",
        ],
        &[
            "Gemfile",
            "Rakefile",
            "Guardfile",
            "Podfile",
            "Vagrantfile",
            "Brewfile",
            "Fastfile",
            "Capfile",
            ".irbrc",
            ".pryrc",
        ],
        &["ruby", "jruby", "macruby", "rake"],
    ),
    lang(
        "Crystal",
        "Crystal",
        Some("#"),
        None,
        &["cr"],
        &[],
        &["crystal"],
    ),
    lang(
        "PHP",
        "PHP",
        Some("//"),
        C_BLOCK,
        &[
            "php", "phtml", "php3", "php4", "php5", "php7", "phps", "phpt",
        ],
        &[],
        &["php"],
    ),
    lang(
        "Perl",
        "Perl",
        Some("#"),
        None,
        &["pl", "pm", "pod", "t", "psgi"],
        &[],
        &["perl"],
    ),
    lang(
        "Lua",
        "Lua",
        Some("--"),
        Some(("--[[", "]]")),
        &["lua", "rockspec"],
        &[".luacheckrc"],
        &["lua", "luajit"],
    ),
    lang(
        "Shell",
        "Bourne Again Shell (bash)",
        Some("#"),
        None,
        &[
            "sh", "bash", "zsh", "ksh", "ash", "dash", "ebuild", "eclass",
        ],
        &[
            ".bashrc",
            ".bash_profile",
            ".bash_login",
            ".bash_logout",
            ".bash_aliases",
            ".profile",
            ".zshrc",
            ".zshenv",
            ".zprofile",
            ".zlogin",
            ".zlogout",
            ".envrc",
            "PKGBUILD",
            "APKBUILD",
        ],
        &["sh", "bash", "zsh", "ksh", "dash", "ash"],
    ),
    lang("Fish", "Fish", Some("#"), None, &["fish"], &[], &["fish"]),
    lang(
        "AWK",
        "AWK",
        Some("#"),
        None,
        &["awk"],
        &[],
        &["awk", "gawk", "mawk", "nawk"],
    ),
    lang(
        "Tcl",
        "Tcl",
        Some("#"),
        None,
        &["tcl"],
        &[],
        &["tclsh", "wish"],
    ),
    lang(
        "Batch",
        "Batch File",
        Some("REM"),
        None,
        &["bat", "cmd"],
        &[],
        &[],
    ),
    lang(
        "HTML",
        "HTML",
        None,
        XML_BLOCK,
        &["html", "htm", "xhtml", "shtml"],
        &[],
        &[],
    ),
    lang("Vue", "Vue Component", None, XML_BLOCK, &["vue"], &[], &[]),
    lang("Svelte", "Svelte", None, XML_BLOCK, &["svelte"], &[], &[]),
    lang(
        "Jinja",
        "Jinja2",
        None,
        Some(("{#", "#}")),
        &["j2", "jinja", "jinja2"],
        &[],
        &[],
    ),
    lang(
        "Twig",
        "HTML (Twig)",
        None,
        Some(("{#", "#}")),
        &["twig"],
        &[],
        &[],
    ),
    lang(
        "ERB",
        "HTML (Rails)",
        None,
        Some(("<%#", "%>")),
        &["erb", "rhtml"],
        &[],
        &[],
    ),
    lang(
        "XML",
        "XML",
        None,
        XML_BLOCK,
        &[
            "xml",
            "xsd",
            "xsl",
            "xslt",
            "svg",
            "plist",
            "rss",
            "atom",
            "xaml",
            "csproj",
            "fsproj",
            "vcxproj",
            "props",
            "targets",
            "storyboard",
            "xib",
            "wsdl",
        ],
        &[],
        &[],
    ),
    lang("CSS", "CSS", None, C_BLOCK, &["css"], &[], &[]),
    lang("SCSS", "SCSS", Some("//"), C_BLOCK, &["scss"], &[], &[]),
    lang("Sass", "Sass", Some("//"), C_BLOCK, &["sass"], &[], &[]),
    lang("Less", "Less", Some("//"), C_BLOCK, &["less"], &[], &[]),
    lang(
        "Stylus",
        "Stylus",
        Some("//"),
        C_BLOCK,
        &["styl", "stylus"],
        &[],
        &[],
    ),
    lang(
        "JSON",
        "JSON",
        None,
        None,
        &[
            "json",
            "geojson",
            "webmanifest",
            "har",
            "ipynb",
            "jsonl",
            "ndjson",
            "avsc",
        ],
        &[
            ".prettierrc",
            ".babelrc",
            ".eslintrc",
            "composer.lock",
            "flake.lock",
            "Pipfile.lock",
            ".watchmanconfig",
        ],
        &[],
    ),
    // Same grammar; these dialects allow comments.
    lang(
        "JSON with Comments",
        "JSON",
        Some("//"),
        C_BLOCK,
        &[
            "jsonc",
            "json5",
            "code-workspace",
            "sublime-settings",
            "sublime-keymap",
        ],
        &[
            "tsconfig.json",
            "jsconfig.json",
            ".swcrc",
            "devcontainer.json",
            "settings.json",
            "keybindings.json",
            "launch.json",
            "tasks.json",
            "extensions.json",
        ],
        &[],
    ),
    lang(
        "Jsonnet",
        "jsonnet",
        Some("//"),
        C_BLOCK,
        &["jsonnet", "libsonnet"],
        &[],
        &[],
    ),
    lang(
        "YAML",
        "YAML",
        Some("#"),
        None,
        &["yaml", "yml"],
        &[".clang-format", ".clang-tidy", ".yamllint"],
        &[],
    ),
    lang(
        "TOML",
        "TOML",
        Some("#"),
        None,
        &["toml"],
        &[
            "Cargo.lock",
            "Pipfile",
            "poetry.lock",
            "uv.lock",
            "pdm.lock",
            "Gopkg.lock",
        ],
        &[],
    ),
    lang(
        "INI",
        "INI",
        Some(";"),
        None,
        &["ini", "cfg", "inf", "desktop", "service", "socket", "timer"],
        &[
            ".editorconfig",
            ".coveragerc",
            ".pylintrc",
            ".npmrc",
            "hgrc",
            ".hgrc",
        ],
        &[],
    ),
    lang(
        "Properties",
        "Java Properties",
        Some("#"),
        None,
        &["properties"],
        &[],
        &[],
    ),
    lang(
        "Env",
        "DotENV",
        Some("#"),
        None,
        &["env"],
        &[".env", ".env.*", ".flaskenv"],
        &[],
    ),
    lang(
        "Markdown",
        "Markdown",
        None,
        XML_BLOCK,
        &["md", "markdown", "mdown", "mkd", "mkdn", "mdx"],
        &[],
        &[],
    ),
    lang(
        "reStructuredText",
        "reStructuredText",
        None,
        None,
        &["rst", "rest"],
        &[],
        &[],
    ),
    lang(
        "AsciiDoc",
        "AsciiDoc (Asciidoctor)",
        Some("//"),
        None,
        &["adoc", "asciidoc"],
        &[],
        &[],
    ),
    lang(
        "LaTeX",
        "LaTeX",
        Some("%"),
        None,
        &["tex", "ltx", "sty", "cls"],
        &[],
        &[],
    ),
    lang("BibTeX", "BibTeX", Some("%"), None, &["bib"], &[], &[]),
    lang("Org", "orgmode", Some("#"), None, &["org"], &[], &[]),
    lang(
        "SQL",
        "SQL",
        Some("--"),
        C_BLOCK,
        &["sql", "ddl", "dml", "psql", "pgsql", "mysql"],
        &[],
        &[],
    ),
    lang(
        "Dockerfile",
        "Dockerfile",
        Some("#"),
        None,
        &["dockerfile", "containerfile"],
        &[
            "Dockerfile",
            "Containerfile",
            "Dockerfile.*",
            "Containerfile.*",
            "dockerfile",
        ],
        &[],
    ),
    lang(
        "Makefile",
        "Makefile",
        Some("#"),
        None,
        &["mk", "mak", "make"],
        &[
            "Makefile",
            "makefile",
            "GNUmakefile",
            "Makefile.am",
            "Makefile.in",
            "OCamlMakefile",
            "BSDmakefile",
        ],
        &["make"],
    ),
    lang(
        "CMake",
        "CMake",
        Some("#"),
        Some(("#[[", "]]")),
        &["cmake"],
        &["CMakeLists.txt"],
        &[],
    ),
    lang("Ninja", "Ninja", Some("#"), None, &["ninja"], &[], &[]),
    lang("Nix", "Nix", Some("#"), C_BLOCK, &["nix"], &[], &[]),
    lang(
        "Terraform",
        "Terraform",
        Some("#"),
        C_BLOCK,
        &["tf", "tfvars", "hcl"],
        &[],
        &[],
    ),
    lang(
        "GraphQL",
        "GraphQL",
        Some("#"),
        None,
        &["graphql", "graphqls", "gql"],
        &[],
        &[],
    ),
    lang(
        "Protocol Buffers",
        "Protocol Buffer",
        Some("//"),
        C_BLOCK,
        &["proto"],
        &[],
        &[],
    ),
    lang(
        "Haskell",
        "Haskell",
        Some("--"),
        Some(("{-", "-}")),
        &["hs", "hs-boot"],
        &[],
        &["runhaskell", "runghc", "stack"],
    ),
    lang(
        "Elm",
        "Elm",
        Some("--"),
        Some(("{-", "-}")),
        &["elm"],
        &[],
        &[],
    ),
    lang(
        "PureScript",
        "PureScript",
        Some("--"),
        Some(("{-", "-}")),
        &["purs"],
        &[],
        &[],
    ),
    lang(
        "OCaml",
        "OCaml",
        None,
        Some(("(*", "*)")),
        &["ml", "mli"],
        &[],
        &["ocaml"],
    ),
    lang(
        "F#",
        "F#",
        Some("//"),
        Some(("(*", "*)")),
        &["fs", "fsi", "fsx"],
        &[],
        &[],
    ),
    lang(
        "Elixir",
        "Elixir",
        Some("#"),
        None,
        &["ex", "exs"],
        &["mix.lock"],
        &["elixir"],
    ),
    lang(
        "Erlang",
        "Erlang",
        Some("%"),
        None,
        &["erl", "hrl", "escript"],
        &["rebar.config", "rebar.lock"],
        &["escript"],
    ),
    lang(
        "Clojure",
        "Clojure",
        Some(";"),
        None,
        &["clj", "cljs", "cljc", "edn", "bb"],
        &[],
        &["bb", "clojure"],
    ),
    lang(
        "Lisp",
        "Lisp",
        Some(";"),
        Some(("#|", "|#")),
        &["lisp", "cl", "el", "lsp", "scm", "ss"],
        &[".emacs"],
        &["sbcl", "guile"],
    ),
    lang(
        "Racket",
        "Racket",
        Some(";"),
        Some(("#|", "|#")),
        &["rkt"],
        &[],
        &["racket"],
    ),
    lang(
        "R",
        "R",
        Some("#"),
        None,
        &["r", "rprofile"],
        &[".Rprofile"],
        &["rscript"],
    ),
    lang(
        "Julia",
        "Julia",
        Some("#"),
        Some(("#=", "=#")),
        &["jl"],
        &[],
        &["julia"],
    ),
    lang(
        "Nim",
        "Nim",
        Some("#"),
        Some(("#[", "]#")),
        &["nim", "nims", "nimble"],
        &[],
        &[],
    ),
    lang(
        "Fortran",
        "Fortran (Modern)",
        Some("!"),
        None,
        &["f90", "f95", "f03", "f08"],
        &[],
        &[],
    ),
    lang(
        "Assembly",
        "Assembly (x86_64)",
        Some(";"),
        None,
        &["asm", "nasm", "yasm", "s"],
        &[],
        &[],
    ),
    lang(
        "GLSL",
        "GLSL",
        Some("//"),
        C_BLOCK,
        &["glsl", "vert", "frag", "geom", "comp", "tesc", "tese"],
        &[],
        &[],
    ),
    lang("WGSL", "WGSL", Some("//"), None, &["wgsl"], &[], &[]),
    lang("Verilog", "Verilog", Some("//"), C_BLOCK, &["v"], &[], &[]),
    lang(
        "SystemVerilog",
        "SystemVerilog",
        Some("//"),
        C_BLOCK,
        &["sv", "svh"],
        &[],
        &[],
    ),
    lang(
        "Vim Script",
        "VimL",
        Some("\""),
        None,
        &["vim"],
        &[".vimrc", ".gvimrc", "_vimrc", "vimrc"],
        &[],
    ),
    lang(
        "Diff",
        "Diff",
        None,
        None,
        &["diff", "patch", "rej"],
        &[],
        &[],
    ),
    lang(
        "Git Commit",
        "Git Commit",
        Some("#"),
        None,
        &[],
        &["COMMIT_EDITMSG", "MERGE_MSG", "TAG_EDITMSG", "SQUASH_MSG"],
        &[],
    ),
    lang(
        "Git Rebase",
        "Git Rebase Todo",
        Some("#"),
        None,
        &[],
        &["git-rebase-todo"],
        &[],
    ),
    lang(
        "Git Ignore",
        "Git Ignore",
        Some("#"),
        None,
        &["gitignore"],
        &[
            ".gitignore",
            ".dockerignore",
            ".ignore",
            ".rgignore",
            ".npmignore",
            ".prettierignore",
            ".eslintignore",
        ],
        &[],
    ),
    lang(
        "Git Config",
        "Git Config",
        Some("#"),
        None,
        &["gitconfig"],
        &[".gitconfig", ".gitmodules"],
        &[],
    ),
    lang(
        "Git Attributes",
        "Git Attributes",
        Some("#"),
        None,
        &["gitattributes"],
        &[".gitattributes"],
        &[],
    ),
    lang(
        "SSH Config",
        "SSH Config",
        Some("#"),
        None,
        &[],
        &["ssh_config", "config.ssh"],
        &[],
    ),
    lang("Nginx", "nginx", Some("#"), None, &[], &["nginx.conf"], &[]),
    lang(
        "Apache Conf",
        "Apache Conf",
        Some("#"),
        None,
        &["htaccess"],
        &[".htaccess"],
        &[],
    ),
    lang(
        "CSV",
        "Comma Separated Values",
        None,
        None,
        &["csv", "tsv"],
        &[],
        &[],
    ),
    lang(
        "Requirements",
        "Requirements.txt",
        Some("#"),
        None,
        &[],
        &["requirements.txt", "requirements.in", "constraints.txt"],
        &[],
    ),
    lang(
        "Crontab",
        "Crontab",
        Some("#"),
        None,
        &[],
        &["crontab"],
        &[],
    ),
    lang(
        "HTTP",
        "HTTP Request and Response",
        Some("#"),
        None,
        &["http"],
        &[],
        &[],
    ),
    lang("Log", "log", None, None, &["log"], &[], &[]),
];

/// Finds the language of a file: by file name, then extension, then the first line.
pub fn detect(path: &Path, first_line: &str) -> &'static Language {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    by_name(name)
        .or_else(|| by_extension(name))
        .or_else(|| by_first_line(first_line))
        .unwrap_or(&PLAIN)
}

/// Looks a language up by its display name or syntax name, ignoring case.
pub fn by_display_name(name: &str) -> Option<&'static Language> {
    LANGUAGES
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(name))
        .or_else(|| {
            LANGUAGES
                .iter()
                .find(|l| l.syntax.is_some_and(|s| s.eq_ignore_ascii_case(name)))
        })
}

/// Fence words that are neither a name, an extension nor an interpreter.
const FENCE_ALIASES: &[(&str, &str)] = &[
    ("shell", "sh"),
    ("console", "sh"),
    ("shellsession", "sh"),
    ("shellscript", "sh"),
    ("golang", "go"),
    ("csharp", "cs"),
    ("objc", "m"),
    ("objective-c", "m"),
    ("docker", "dockerfile"),
    ("make", "mk"),
    ("terraform", "tf"),
    ("protobuf", "proto"),
    ("text", ""),
];

/// The language of a fenced code block from its info string ("rust",
/// "```{.python}", "js,ignore"): by name, then as an extension, then as an
/// interpreter. Only languages that highlight.
pub fn for_fence(info: &str) -> Option<&'static Language> {
    let info = info.trim_start();
    let info = info
        .strip_prefix("{.")
        .or_else(|| info.strip_prefix('{'))
        .or_else(|| info.strip_prefix('.'))
        .unwrap_or(info);
    let word = info
        .split(|c: char| c.is_whitespace() || c == ',' || c == '}')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if word.is_empty() {
        return None;
    }
    let word = FENCE_ALIASES
        .iter()
        .find(|(alias, _)| *alias == word)
        .map_or(word.as_str(), |(_, ext)| ext);
    if word.is_empty() {
        return None;
    }
    by_display_name(word)
        .or_else(|| by_extension(&format!("x.{word}")))
        .or_else(|| {
            let prog = word.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
            LANGUAGES.iter().find(|l| l.interpreters.contains(&prog))
        })
        .filter(|l| l.syntax.is_some())
}

fn name_matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.len() > prefix.len() && name.starts_with(prefix),
        None => name == pattern,
    }
}

fn by_name(name: &str) -> Option<&'static Language> {
    if name.is_empty() {
        return None;
    }
    let find = |name: &str| {
        LANGUAGES
            .iter()
            .find(|l| l.files.iter().any(|p| name_matches(p, name)))
    };
    find(name).or_else(|| {
        // "makefile", "DOCKERFILE", "Cmakelists.txt" and the like.
        let lower = name.to_ascii_lowercase();
        LANGUAGES.iter().find(|l| {
            l.files
                .iter()
                .any(|p| name_matches(&p.to_ascii_lowercase(), &lower))
        })
    })
}

fn by_extension(name: &str) -> Option<&'static Language> {
    let lower = name.to_ascii_lowercase();
    // Try the longest suffix first so "conf.ini" style entries can win over "ini".
    let mut rest = lower.as_str();
    // A leading dot is part of the name, not an extension (".bashrc" is handled by name).
    let start = usize::from(rest.starts_with('.'));
    rest = &rest[start..];
    while let Some(dot) = rest.find('.') {
        let ext = &rest[dot + 1..];
        if ext.is_empty() {
            break;
        }
        if let Some(l) = LANGUAGES.iter().find(|l| l.exts.contains(&ext)) {
            return Some(l);
        }
        rest = ext;
    }
    None
}

fn by_first_line(line: &str) -> Option<&'static Language> {
    let line = line.trim_start_matches('\u{feff}');
    if let Some(rest) = line.strip_prefix("#!") {
        return interpreter(rest).and_then(|i| {
            LANGUAGES
                .iter()
                .find(|l| l.interpreters.contains(&i.as_str()))
        });
    }
    let t = line.trim_start();
    let lower = t.get(..t.len().min(16)).unwrap_or("").to_ascii_lowercase();
    if t.starts_with("<?php") {
        return by_display_name("PHP");
    }
    if lower.starts_with("<?xml") {
        return by_display_name("XML");
    }
    if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
        return by_display_name("HTML");
    }
    if t.starts_with("diff --git ") {
        return by_display_name("Diff");
    }
    None
}

/// The program a `#!` line runs, without path and version: "/usr/bin/env -S python3.12 -u" gives "python".
fn interpreter(rest: &str) -> Option<String> {
    let mut words = rest.split_whitespace();
    let first = words.next()?;
    let mut prog = first.rsplit('/').next().unwrap_or(first);
    if prog == "env" {
        // Skip env's own flags and VAR=value pairs.
        prog = words.find(|w| !w.starts_with('-') && !w.contains('='))?;
    }
    let prog = prog.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    (!prog.is_empty()).then(|| prog.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(path: &str) -> &'static str {
        detect(Path::new(path), "").name
    }

    fn sb(line: &str) -> &'static str {
        detect(Path::new("script"), line).name
    }

    #[test]
    fn fences() {
        let f = |info: &str| for_fence(info).map(|l| l.name);
        let cases = [
            ("rust", "Rust"),
            ("rs", "Rust"),
            ("Rust", "Rust"),
            ("py", "Python"),
            ("python", "Python"),
            ("python3", "Python"),
            ("js", "JavaScript"),
            ("javascript", "JavaScript"),
            ("ts", "TypeScript"),
            ("typescript", "TypeScript"),
            ("tsx", "TSX"),
            ("sh", "Shell"),
            ("bash", "Shell"),
            ("zsh", "Shell"),
            ("shell", "Shell"),
            ("console", "Shell"),
            ("c++", "C++"),
            ("cpp", "C++"),
            ("c", "C"),
            ("yml", "YAML"),
            ("yaml", "YAML"),
            ("json", "JSON"),
            ("toml", "TOML"),
            ("diff", "Diff"),
            ("patch", "Diff"),
            ("html", "HTML"),
            ("css", "CSS"),
            ("go", "Go"),
            ("golang", "Go"),
            ("rb", "Ruby"),
            ("ruby", "Ruby"),
            ("swift", "Swift"),
            ("sql", "SQL"),
            ("csharp", "C#"),
            ("c#", "C#"),
            ("node", "JavaScript"),
            ("markdown", "Markdown"),
            // Attributes and the rest of the line.
            ("rust,ignore", "Rust"),
            ("rust no_run", "Rust"),
            ("{.python}", "Python"),
            ("{.python .numberLines}", "Python"),
            (".rb", "Ruby"),
            ("  RUST  ", "Rust"),
        ];
        for (info, want) in cases {
            assert_eq!(f(info), Some(want), "{info:?}");
        }
        for info in [
            "",
            " ",
            "text",
            "txt",
            "plaintext",
            "nonsense",
            "{}",
            "\"><script>",
        ] {
            assert_eq!(f(info), None, "{info:?}");
        }
    }

    #[test]
    fn extensions() {
        let cases = [
            ("main.rs", "Rust"),
            ("a.py", "Python"),
            ("a.pyi", "Python"),
            ("a.js", "JavaScript"),
            ("a.mjs", "JavaScript"),
            ("a.jsx", "JavaScript JSX"),
            ("a.ts", "TypeScript"),
            ("a.tsx", "TSX"),
            ("a.go", "Go"),
            ("a.c", "C"),
            ("a.h", "C++"),
            ("a.hpp", "C++"),
            ("a.cc", "C++"),
            ("a.cxx", "C++"),
            ("a.cpp", "C++"),
            ("A.java", "Java"),
            ("a.kt", "Kotlin"),
            ("build.gradle.kts", "Kotlin"),
            ("a.swift", "Swift"),
            ("a.rb", "Ruby"),
            ("x.gemspec", "Ruby"),
            ("a.php", "PHP"),
            ("a.cs", "C#"),
            ("index.html", "HTML"),
            ("a.htm", "HTML"),
            ("a.css", "CSS"),
            ("a.scss", "SCSS"),
            ("a.json", "JSON"),
            ("a.jsonc", "JSON with Comments"),
            ("a.json5", "JSON with Comments"),
            ("a.yaml", "YAML"),
            ("a.yml", "YAML"),
            ("a.toml", "TOML"),
            ("README.md", "Markdown"),
            ("a.sh", "Shell"),
            ("a.bash", "Shell"),
            ("a.zsh", "Shell"),
            ("a.sql", "SQL"),
            ("app.dockerfile", "Dockerfile"),
            ("rules.mk", "Makefile"),
            ("a.lua", "Lua"),
            ("a.diff", "Diff"),
            ("a.patch", "Diff"),
            ("a.xml", "XML"),
            ("a.svg", "XML"),
            ("a.ini", "INI"),
            ("a.zig", "Zig"),
            ("a.ex", "Elixir"),
            ("a.exs", "Elixir"),
            ("a.hs", "Haskell"),
            ("a.scala", "Scala"),
            ("a.r", "R"),
            ("a.R", "R"),
            ("a.pl", "Perl"),
            ("a.nix", "Nix"),
            ("a.cmake", "CMake"),
            ("main.tf", "Terraform"),
            ("a.hcl", "Terraform"),
            ("a.graphql", "GraphQL"),
            ("a.proto", "Protocol Buffers"),
            ("a.dart", "Dart"),
            ("a.clj", "Clojure"),
            ("a.ml", "OCaml"),
            ("a.vue", "Vue"),
            ("a.svelte", "Svelte"),
            ("a.tar.gz", "Plain Text"),
            ("notes.txt", "Plain Text"),
            ("noext", "Plain Text"),
            ("", "Plain Text"),
            ("dir/sub/x.rs", "Rust"),
        ];
        for (path, want) in cases {
            assert_eq!(d(path), want, "{path}");
        }
    }

    #[test]
    fn case_insensitive() {
        assert_eq!(d("MAIN.RS"), "Rust");
        assert_eq!(d("Foo.Py"), "Python");
        assert_eq!(d("X.JSON"), "JSON");
        assert_eq!(d("makefile"), "Makefile");
        assert_eq!(d("DOCKERFILE"), "Dockerfile");
        assert_eq!(d("cmakelists.txt"), "CMake");
    }

    #[test]
    fn file_names() {
        let cases = [
            ("Dockerfile", "Dockerfile"),
            ("Dockerfile.dev", "Dockerfile"),
            ("Containerfile", "Dockerfile"),
            ("Makefile", "Makefile"),
            ("GNUmakefile", "Makefile"),
            ("CMakeLists.txt", "CMake"),
            ("Gemfile", "Ruby"),
            ("Rakefile", "Ruby"),
            ("Cargo.lock", "TOML"),
            (".bashrc", "Shell"),
            (".zshrc", "Shell"),
            (".profile", "Shell"),
            (".zprofile", "Shell"),
            (".bash_profile", "Shell"),
            ("/home/u/.bashrc", "Shell"),
            (".gitignore", "Git Ignore"),
            ("COMMIT_EDITMSG", "Git Commit"),
            (".env", "Env"),
            (".env.local", "Env"),
            ("tsconfig.json", "JSON with Comments"),
            ("requirements.txt", "Requirements"),
            ("Jenkinsfile", "Groovy"),
            (".editorconfig", "INI"),
        ];
        for (path, want) in cases {
            assert_eq!(d(path), want, "{path}");
        }
    }

    #[test]
    fn shebangs() {
        let cases = [
            ("#!/usr/bin/env python3", "Python"),
            ("#!/usr/bin/python3.12", "Python"),
            ("#!/usr/bin/env python", "Python"),
            ("#!/bin/bash", "Shell"),
            ("#!/bin/sh", "Shell"),
            ("#!/usr/bin/env zsh", "Shell"),
            ("#! /bin/bash -e", "Shell"),
            ("#!/usr/bin/env -S node --no-warnings", "JavaScript"),
            ("#!/usr/bin/env node", "JavaScript"),
            ("#!/usr/bin/env ruby", "Ruby"),
            ("#!/usr/bin/perl -w", "Perl"),
            ("#!/usr/bin/env -S deno run", "TypeScript"),
            ("#!/usr/bin/env lua5.4", "Lua"),
            ("#!/usr/bin/env FOO=1 python3", "Python"),
            ("#!/usr/bin/env php", "PHP"),
            ("<?php echo 1;", "PHP"),
            ("<?xml version=\"1.0\"?>", "XML"),
            ("<!DOCTYPE html>", "HTML"),
            ("#!/usr/bin/env unknownthing", "Plain Text"),
            ("hello", "Plain Text"),
            ("#!", "Plain Text"),
        ];
        for (line, want) in cases {
            assert_eq!(sb(line), want, "{line}");
        }
        // The extension wins over the first line.
        assert_eq!(detect(Path::new("a.rs"), "#!/bin/bash").name, "Rust");
    }

    #[test]
    fn unknown_is_plain() {
        let l = detect(Path::new("weird.zzz"), "nothing");
        assert!(std::ptr::eq(l, &PLAIN));
        assert!(l.syntax.is_none());
    }

    #[test]
    fn comment_tokens() {
        let get = |n: &str| by_display_name(n).unwrap();
        assert_eq!(get("JSON").line_comment, None);
        assert_eq!(get("JSON").block_comment, None);
        for n in ["HTML", "XML", "Markdown"] {
            assert_eq!(get(n).line_comment, None, "{n}");
            assert_eq!(get(n).block_comment, Some(("<!--", "-->")), "{n}");
        }
        assert_eq!(get("CSS").line_comment, None);
        assert_eq!(get("CSS").block_comment, Some(("/*", "*/")));
        assert_eq!(get("SQL").line_comment, Some("--"));
        assert_eq!(get("Lua").line_comment, Some("--"));
        assert_eq!(get("Python").line_comment, Some("#"));
        assert_eq!(get("Rust").line_comment, Some("//"));
        assert_eq!(get("YAML").line_comment, Some("#"));
    }

    #[test]
    fn table_is_sane() {
        for l in LANGUAGES {
            for e in l.exts {
                assert_eq!(
                    *e,
                    e.to_ascii_lowercase(),
                    "{}: extensions are lower case",
                    l.name
                );
                assert!(!e.starts_with('.'), "{}: {e}", l.name);
            }
            // Each extension leads back to its own row (no row is shadowed by an earlier one).
            for e in l.exts {
                assert_eq!(
                    by_extension(&format!("x.{e}")).unwrap().name,
                    l.name,
                    "extension {e}"
                );
            }
            for f in l.files {
                let f = f.replace('*', "x");
                assert_eq!(by_name(&f).unwrap().name, l.name, "file {f}");
            }
            for i in l.interpreters {
                let row = LANGUAGES
                    .iter()
                    .find(|r| r.interpreters.contains(i))
                    .unwrap();
                assert_eq!(row.name, l.name, "interpreter {i}");
            }
        }
    }
}
