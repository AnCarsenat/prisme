//! Every command Pr1sme knows by name, documented: what it takes, what it does, an example.
//! Autocompletion, the Toolbox's help line and the tests all read this one list.
//!
//! [`Where::Home`] names work everywhere (Calc and CAS); [`Where::Cas`] ones only in the CAS,
//! where Giac runs them; [`Where::App`] ones are the app commands ([`crate::request`]), which
//! Calc and the CAS run themselves on a line of their own.

/// Where a command runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    /// The Home view's maths (Calc), and the CAS too.
    Home,
    /// Only the CAS.
    Cas,
    /// An app command, in Calc and the CAS: `graph(x^2)` ([`crate::request`]).
    App,
}

impl Where {
    /// Usable in Calc's Home view (everything is usable in the CAS).
    pub fn in_home(self) -> bool {
        self != Where::Cas
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Doc {
    pub name: &'static str,
    /// What goes in the brackets, "" for a constant.
    pub args: &'static str,
    pub about: &'static str,
    /// A command that works as typed (the tests run every CAS example on Giac).
    pub example: &'static str,
    pub at: Where,
}

const fn h(name: &'static str, args: &'static str, about: &'static str, example: &'static str) -> Doc {
    Doc { name, args, about, example, at: Where::Home }
}

const fn a(name: &'static str, args: &'static str, about: &'static str, example: &'static str) -> Doc {
    Doc { name, args, about, example, at: Where::App }
}

const fn c(name: &'static str, args: &'static str, about: &'static str, example: &'static str) -> Doc {
    Doc { name, args, about, example, at: Where::Cas }
}

/// A to Z within each group; the order is only for reading.
pub const DOCS: &[Doc] = &[
    // ---- Home view maths (Calc and CAS) ----
    h("abs", "x", "absolute value", "abs(-3)"),
    h("acos", "x", "arccosine", "acos(0.5)"),
    h("acosh", "x", "inverse hyperbolic cosine", "acosh(2)"),
    h("asin", "x", "arcsine", "asin(0.5)"),
    h("asinh", "x", "inverse hyperbolic sine", "asinh(1)"),
    h("atan", "x", "arctangent", "atan(1)"),
    h("atanh", "x", "inverse hyperbolic tangent", "atanh(0.5)"),
    h("ceil", "x", "round up", "ceil(2.1)"),
    h("cos", "x", "cosine", "cos(0)"),
    h("cosh", "x", "hyperbolic cosine", "cosh(1)"),
    h("exp", "x", "e to the power x", "exp(1)"),
    h("floor", "x", "round down", "floor(2.9)"),
    h("ln", "x", "natural logarithm", "ln(e)"),
    h("log", "x", "logarithm base 10", "log(1000)"),
    h("round", "x", "round to nearest", "round(2.5)"),
    h("sin", "x", "sine", "sin(0)"),
    h("sinh", "x", "hyperbolic sine", "sinh(1)"),
    h("sqrt", "x", "square root", "sqrt(16)"),
    h("tan", "x", "tangent", "tan(0)"),
    h("tanh", "x", "hyperbolic tangent", "tanh(1)"),
    h("pi", "", "3.14159...", "pi"),
    h("e", "", "2.71828...", "e"),
    h("ans", "", "last answer", "ans"),
    // ---- Algebra ----
    c("simplify", "expr", "simplify", "simplify((x^2-1)/(x-1))"),
    c("factor", "expr", "factor", "factor(x^2-1)"),
    c("cfactor", "expr", "factor over complex numbers", "cfactor(x^2+1)"),
    c("expand", "expr", "expand", "expand((x+1)^3)"),
    c("partfrac", "expr", "partial fractions", "partfrac(1/(x^2-1))"),
    c("propfrac", "fraction", "proper fraction", "propfrac(7/3)"),
    c("normal", "expr", "normal form", "normal(1/x+1/(x+1))"),
    c("collect", "expr", "collect like terms", "collect(x+2*x+y)"),
    c("subst", "expr, x=value", "substitute", "subst(x^2+1,x=3)"),
    c("numer", "fraction", "numerator", "numer((x+1)/x)"),
    c("denom", "fraction", "denominator", "denom((x+1)/x)"),
    c("approx", "expr", "decimal value", "approx(sqrt(2))"),
    c("exact", "decimal", "exact value", "exact(0.75)"),
    c("max", "a, b", "larger", "max(3,7)"),
    c("min", "a, b", "smaller", "min(3,7)"),
    c("sign", "x", "sign: -1, 0 or 1", "sign(-4)"),
    // ---- Rewrite ----
    c("texpand", "expr", "expand trigonometry", "texpand(sin(2*x))"),
    c("tcollect", "expr", "collect trigonometry", "tcollect(sin(x)*cos(x))"),
    c("tlin", "expr", "linearize trigonometry", "tlin(sin(x)^2)"),
    c("tsimplify", "expr", "simplify trigonometry", "tsimplify(sin(x)^2+cos(x)^2)"),
    c("trigsin", "expr", "in terms of sin", "trigsin(cos(x)^2)"),
    c("trigcos", "expr", "in terms of cos", "trigcos(sin(x)^2)"),
    c("trigtan", "expr", "in terms of tan", "trigtan(sin(x)/cos(x))"),
    c("halftan", "expr", "half-angle tangent", "halftan(sin(x))"),
    c("lncollect", "expr", "collect logarithms", "lncollect(ln(2)+ln(x))"),
    c("lnexpand", "expr", "expand logarithms", "lnexpand(ln(2*x))"),
    c("exp2trig", "expr", "exponentials to trigonometry", "exp2trig(exp(i*x))"),
    c("trig2exp", "expr", "trigonometry to exponentials", "trig2exp(sin(x))"),
    // ---- Calculus ----
    c("diff", "expr, x", "derivative", "diff(x^3*sin(x),x)"),
    c("int", "expr, x[, a, b]", "integral (definite with a, b)", "int(x^2,x,0,1)"),
    c("integrate", "expr, x[, a, b]", "integral (same as int)", "integrate(1/x,x)"),
    c("limit", "expr, x, a", "limit as x goes to a", "limit(sin(x)/x,x,0)"),
    c("series", "expr, x=a, n", "series expansion", "series(exp(x),x=0,4)"),
    c("taylor", "expr, x=a, n", "Taylor polynomial", "taylor(cos(x),x=0,4)"),
    c("sum", "expr, k, a, b", "sum for k from a to b", "sum(k^2,k,1,10)"),
    c("product", "expr, k, a, b", "product for k from a to b", "product(k,k,1,5)"),
    c("laplace", "f, t, s", "Laplace transform", "laplace(sin(t),t,s)"),
    c("ilaplace", "F, s, t", "inverse Laplace transform", "ilaplace(1/(s^2+1),s,t)"),
    c("curl", "field, vars", "curl", "curl([y,-x,0],[x,y,z])"),
    c("grad", "expr, vars", "gradient", "grad(x^2*y,[x,y])"),
    c("divergence", "field, vars", "divergence", "divergence([x,y],[x,y])"),
    // ---- Solve ----
    c("solve", "eq, x", "solve exactly", "solve(x^2-3*x+2=0,x)"),
    c("csolve", "eq, x", "solve in complex numbers", "csolve(x^2+1=0,x)"),
    c("fsolve", "eq, x", "solve numerically", "fsolve(cos(x)=x,x)"),
    c("linsolve", "[eqs], [vars]", "linear system", "linsolve([x+y=3,x-y=1],[x,y])"),
    c("desolve", "diff eq, y", "differential equation", "desolve(y'=2*y,y)"),
    c("rsolve", "recurrence, u(n), start", "recurrence", "rsolve(u(n+1)=2*u(n),u(n),u(0)=1)"),
    // ---- Integer ----
    c("ifactor", "n", "prime factors", "ifactor(360)"),
    c("isprime", "n", "is it prime?", "isprime(97)"),
    c("nextprime", "n", "next prime", "nextprime(100)"),
    c("prevprime", "n", "previous prime", "prevprime(100)"),
    c("gcd", "a, b", "greatest common divisor", "gcd(12,18)"),
    c("lcm", "a, b", "least common multiple", "lcm(4,6)"),
    c("iquo", "a, b", "integer quotient", "iquo(17,5)"),
    c("irem", "a, b", "integer remainder", "irem(17,5)"),
    c("powmod", "a, n, m", "a^n mod m", "powmod(2,10,7)"),
    c("idivis", "n", "divisors", "idivis(12)"),
    c("euler", "n", "Euler's phi", "euler(12)"),
    c("iabcuv", "a, b, c", "solve a*u+b*v=c", "iabcuv(3,5,1)"),
    // ---- Polynomial ----
    c("degree", "p", "degree", "degree(x^3+1)"),
    c("coeff", "p, x, n", "coefficient of x^n", "coeff(x^2+3*x,x,1)"),
    c("lcoeff", "p", "leading coefficient", "lcoeff(3*x^2+1)"),
    c("quo", "p, q", "quotient", "quo(x^2-1,x-1)"),
    c("rem", "p, q", "remainder", "rem(x^2+1,x-1)"),
    c("proot", "coefficients", "numeric roots", "proot([1,0,-2])"),
    c("pcoeff", "roots", "polynomial from roots", "pcoeff([1,2])"),
    c("horner", "p, a", "value at a (Horner)", "horner(x^2+1,2)"),
    // ---- Matrix and vectors ----
    c("det", "M", "determinant", "det([[1,2],[3,4]])"),
    c("inv", "M", "inverse", "inv([[1,2],[3,4]])"),
    c("transpose", "M", "transpose", "transpose([[1,2],[3,4]])"),
    c("rref", "M", "reduced row echelon form", "rref([[1,2],[3,4]])"),
    c("rank", "M", "rank", "rank([[1,2],[2,4]])"),
    c("trace", "M", "trace", "trace([[1,2],[3,4]])"),
    c("ker", "M", "kernel", "ker([[1,2],[2,4]])"),
    c("eigenvals", "M", "eigenvalues", "eigenvals([[2,1],[1,2]])"),
    c("eigenvects", "M", "eigenvectors", "eigenvects([[2,1],[1,2]])"),
    c("idn", "n", "identity matrix", "idn(3)"),
    c("dot", "u, v", "dot product", "dot([1,2],[3,4])"),
    c("cross", "u, v", "cross product", "cross([1,0,0],[0,1,0])"),
    c("norm", "v", "length", "norm([3,4])"),
    // ---- Complex ----
    c("re", "z", "real part", "re(3+4*i)"),
    c("im", "z", "imaginary part", "im(3+4*i)"),
    c("arg", "z", "argument", "arg(1+i)"),
    c("conj", "z", "conjugate", "conj(3+4*i)"),
    c("i", "", "the imaginary unit", "i^2"),
    // ---- Probability and statistics ----
    c("comb", "n, k", "combinations", "comb(5,2)"),
    c("perm", "n, k", "permutations", "perm(5,2)"),
    c("factorial", "n", "n!", "factorial(5)"),
    c("rand", "n", "random integer below n", "rand(10)"),
    c("mean", "list", "mean", "mean([1,2,3,4])"),
    c("median", "list", "median", "median([1,2,3,4])"),
    c("stddev", "list", "standard deviation", "stddev([1,2,3,4])"),
    c("variance", "list", "variance", "variance([1,2,3,4])"),
    c("binomial", "n, p, k", "binomial probability", "binomial(10,0.5,3)"),
    c("binomial_cdf", "n, p, k", "binomial P(X<=k)", "binomial_cdf(10,0.5,3)"),
    c("normald", "mu, sigma, x", "normal density", "normald(0,1,0)"),
    c("normald_cdf", "mu, sigma, x", "normal P(X<=x)", "normald_cdf(0,1,1.96)"),
    c("poisson", "lambda, k", "Poisson probability", "poisson(2,3)"),
    // ---- Plot ----
    c("plot", "f[, x=a..b]", "draw f in the history", "plot(sin(x),x=-pi..pi)"),
    c("plotfunc", "f[, x=a..b]", "draw f (same as plot)", "plotfunc(x^2)"),
    // ---- App commands (crate::request::COMMANDS), on a line of their own ----
    a("graph", "f[, g...]", "add to Graph, open its plot", "graph(x^2)"),
    a("sheet", "list or matrix", "numbers into Sheet, open it", "sheet([[1,2],[3,4]])"),
    a("stats", "list[, ylist]", "data into Stats, open its plot", "stats({1,2,2,3})"),
];

/// The documentation of `name`.
pub fn lookup(name: &str) -> Option<&'static Doc> {
    DOCS.iter().find(|d| d.name == name)
}

/// Names starting with `prefix` usable where `cas` says, shortest first then A to Z.
pub fn complete(prefix: &str, cas: bool) -> alloc::vec::Vec<&'static Doc> {
    let mut v: alloc::vec::Vec<&'static Doc> =
        DOCS.iter().filter(|d| d.name.starts_with(prefix) && (cas || d.at.in_home())).collect();
    // The name as typed first (Right then just adds its brackets), then shortest first.
    v.sort_by_key(|d| (d.name != prefix, d.name.len(), d.name));
    // A complete constant needs nothing more: offer only longer names.
    v.retain(|d| !(d.name == prefix && d.args.is_empty()));
    v
}

/// "factor(expr): factor" — a help line short enough for anything.
pub fn help_short(d: &Doc) -> alloc::string::String {
    if d.args.is_empty() {
        alloc::format!("{}: {}", d.name, d.about)
    } else {
        alloc::format!("{}({}): {}", d.name, d.args, d.about)
    }
}

/// "factor(expr): factor   e.g. factor(x^2-1)" — one help line.
pub fn help_line(d: &Doc) -> alloc::string::String {
    if d.args.is_empty() {
        alloc::format!("{}: {}", d.name, d.about)
    } else {
        alloc::format!("{}({}): {}  e.g. {}", d.name, d.args, d.about, d.example)
    }
}

/// The CAS functions every student needs: the tests fail if one is missing here or in the
/// Toolbox (school to first-year university, as KhiCAS and HP's CAS cover).
pub const ESSENTIAL_CAS: &[&str] = &[
    "simplify",
    "factor",
    "expand",
    "partfrac",
    "normal",
    "subst",
    "approx",
    "exact",
    "texpand",
    "tcollect",
    "tlin",
    "diff",
    "int",
    "limit",
    "series",
    "taylor",
    "sum",
    "product",
    "solve",
    "csolve",
    "fsolve",
    "linsolve",
    "desolve",
    "ifactor",
    "isprime",
    "gcd",
    "lcm",
    "iquo",
    "irem",
    "degree",
    "coeff",
    "quo",
    "rem",
    "proot",
    "det",
    "inv",
    "transpose",
    "rref",
    "eigenvals",
    "eigenvects",
    "dot",
    "cross",
    "norm",
    "re",
    "im",
    "arg",
    "conj",
    "comb",
    "perm",
    "factorial",
    "mean",
    "median",
    "stddev",
    "binomial",
    "normald_cdf",
    "plot",
];
