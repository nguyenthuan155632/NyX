//! A busy page, and things that happen on it. Shared by the browser tests
//! and the benchmark.

pub const HTML: &str = include_str!("complex.html");

pub struct Step {
    pub name: &'static str,
    /// What happens.
    pub script: &'static str,
    /// The element whose new look must be reported.
    pub shows: &'static str,
}

const fn step(name: &'static str, script: &'static str, shows: &'static str) -> Step {
    Step {
        name,
        script,
        shows,
    }
}

pub const STEPS: &[Step] = &[
    step(
        "dropdown opens",
        "$('dropdown').style.display = 'block'",
        "dropdown",
    ),
    step(
        "dropdown closes",
        "$('dropdown').style.display = 'none'",
        "banner",
    ),
    step(
        "status text",
        "$('status').textContent = 'Region: Kanto'",
        "status",
    ),
    step("row highlighted", "$('row7').className = 'on'", "row7"),
    step(
        "one digit in the table",
        "$('row9').cells[3].textContent = '8'",
        "row9",
    ),
    step("form refused", "$('send').click()", "email-error"),
    step("name typed", "$('name').value = 'Tanaka'", "name"),
    step(
        "address typed",
        "$('email').value = 'tanaka@example.com'",
        "email",
    ),
    step("form accepted", "$('send').click()", "name-error"),
    step(
        "modal fades in",
        "$('shade').style.display = 'block'; $('modal').offsetTop; $('modal').style.opacity = 1",
        "modal",
    ),
    step("modal closes", "$('shade').style.display = 'none'", "rows"),
    step(
        "toast appears",
        "$('toast').style.display = 'block'",
        "toast",
    ),
    step("toast goes", "$('toast').style.display = 'none'", "corner"),
    step(
        "total counted",
        "$('total').textContent = 'Total: 1,234,567'",
        "total",
    ),
    step("scrolled down", "scrollTo(0, 700)", "row40"),
    step("more rows load", "scrollTo(0, 1500)", "row70"),
    step("back to the top", "scrollTo(0, 0)", "banner"),
];
