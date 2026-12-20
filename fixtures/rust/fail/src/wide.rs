pub struct DepA;
pub struct DepB;
pub struct DepC;
pub struct DepD;
pub struct DepE;
pub struct DepF;
pub struct DepG;
pub struct DepH;
pub struct DepI;

pub struct WideService {
    a: DepA,
    b: DepB,
    c: DepC,
    d: DepD,
    e: DepE,
    f: DepF,
    g: DepG,
    h: DepH,
    i: DepI,
}

impl WideService {
    pub fn new(
        a: DepA,
        b: DepB,
        c: DepC,
        d: DepD,
        e: DepE,
        f: DepF,
        g: DepG,
        h: DepH,
        i: DepI,
    ) -> Self {
        Self {
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            i,
        }
    }
}
