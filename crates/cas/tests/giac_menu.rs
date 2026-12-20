//! Every command the CAS Toolbox offers runs on real Giac (with a typical argument).
#![cfg(feature = "giac")]

use prisme_cas::{giac::Giac, Cas, Settings};

#[test]
fn toolbox_commands_run() {
    let mut g = Giac::new();
    let cases = [
        "simplify((x^2-1)/(x-1))",
        "factor(x^2-1)",
        "expand((x+1)^2)",
        "partfrac(1/(x^2-1))",
        "normal(1/x+1/(x+1))",
        "collect(x+2*x+y)",
        "subst(x^2,x=3)",
        "numer(3/x)",
        "denom(3/x)",
        "texpand(sin(2*x))",
        "tcollect(sin(x)*cos(x))",
        "tlin(sin(x)^2)",
        "trigsin(cos(x)^2)",
        "trigcos(sin(x)^2)",
        "halftan(sin(x))",
        "lncollect(ln(2)+ln(x))",
        "lnexpand(ln(2*x))",
        "exp2trig(exp(i*x))",
        "diff(x^3,x)",
        "int(x^2,x)",
        "int(x,x,0,1)",
        "limit(sin(x)/x,x,0)",
        "series(exp(x),x=0,3)",
        "taylor(sin(x),x=0,5)",
        "sum(k,k,1,10)",
        "product(k,k,1,5)",
        "laplace(sin(t),t,s)",
        "ilaplace(1/(s^2+1),s,t)",
        "solve(x^2=4,x)",
        "csolve(x^2=-1,x)",
        "fsolve(cos(x)=x,x)",
        "linsolve([x+y=2,x-y=0],[x,y])",
        "desolve(y'=y,y)",
        "rsolve(u(n+1)=2*u(n),u(n),u(0)=1)",
        "ifactor(360)",
        "isprime(97)",
        "nextprime(100)",
        "iquo(17,5)",
        "irem(17,5)",
        "powmod(2,10,7)",
        "gcd(12,18)",
        "lcm(4,6)",
        "euler(12)",
        "idivis(12)",
        "degree(x^3+1)",
        "coeff(x^2+3*x,x,1)",
        "proot([1,0,-2])",
        "quo(x^2-1,x-1)",
        "rem(x^2+1,x-1)",
        "lcoeff(3*x^2+1)",
        "det([[1,2],[3,4]])",
        "inv([[1,2],[3,4]])",
        "transpose([[1,2],[3,4]])",
        "rref([[1,2],[3,4]])",
        "eigenvals([[2,0],[0,3]])",
        "eigenvects([[2,0],[0,3]])",
        "rank([[1,2],[2,4]])",
        "trace([[1,2],[3,4]])",
        "re(3+4*i)",
        "im(3+4*i)",
        "abs(3+4*i)",
        "arg(i)",
        "conj(3+4*i)",
        "comb(5,2)",
        "perm(5,2)",
        "factorial(5)",
        "rand(10)",
        "mean([1,2,3])",
        "median([1,2,3])",
        "stddev([1,2,3])",
    ];
    let mut bad = Vec::new();
    for c in cases {
        match g.eval(c, Settings::default()) {
            Ok(r) if !r.contains("Error") && !r.starts_with("undef") => {}
            other => bad.push(format!("{c} -> {other:?}")),
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
