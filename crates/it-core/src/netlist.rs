//! SPICE netlist parser with subcircuit flattening.

use crate::circuit::*;
use crate::value::parse_value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

type Result<T> = std::result::Result<T, ParseError>;

fn err<T>(line: usize, message: impl Into<String>) -> Result<T> {
    Err(ParseError {
        line,
        message: message.into(),
    })
}

const MAX_SUBCKT_DEPTH: usize = 16;

struct RawLine {
    line: usize,
    tokens: Vec<String>,
}

struct Subckt {
    ports: Vec<String>,
    body: Vec<RawLine>,
    line: usize,
}

/// Parses SPICE text into a flattened circuit.
pub fn parse(text: &str) -> Result<Circuit> {
    let (title, logical) = logical_lines(text);
    let mut p = Parser::default();
    p.circuit.title = title;
    p.collect(logical)?;
    p.build()
}

/// Splits the text into the title and logical lines (continuations joined,
/// comments removed), keeping the physical line number where each starts.
fn logical_lines(text: &str) -> (String, Vec<(usize, String)>) {
    let mut lines = text.lines();
    let title = lines.next().unwrap_or("").trim().to_string();
    let mut out: Vec<(usize, String)> = Vec::new();
    for (i, raw) in lines.enumerate() {
        let number = i + 2;
        let line = match raw.find(';') {
            Some(pos) => &raw[..pos],
            None => raw,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('*') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('+') {
            if let Some(last) = out.last_mut() {
                last.1.push(' ');
                last.1.push_str(rest);
                continue;
            }
        }
        out.push((number, trimmed.to_string()));
    }
    (title, out)
}

/// Lowercases and splits a line. Parentheses and commas separate tokens and
/// `a = b` becomes `a=b`. With `keep_parens`, `v(node)=1` stays one token.
fn tokenize(line: &str, keep_parens: bool) -> Vec<String> {
    let mut atoms: Vec<String> = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, atoms: &mut Vec<String>| {
        if !cur.is_empty() {
            atoms.push(std::mem::take(cur));
        }
    };
    for c in line.chars().flat_map(|c| c.to_lowercase()) {
        match c {
            c if c.is_whitespace() || c == ',' => flush(&mut cur, &mut atoms),
            '(' | ')' if !keep_parens => flush(&mut cur, &mut atoms),
            '=' => {
                flush(&mut cur, &mut atoms);
                atoms.push("=".to_string());
            }
            c => cur.push(c),
        }
    }
    flush(&mut cur, &mut atoms);
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < atoms.len() {
        if i + 2 < atoms.len() && atoms[i + 1] == "=" && atoms[i] != "=" && atoms[i + 2] != "=" {
            tokens.push(format!("{}={}", atoms[i], atoms[i + 2]));
            i += 3;
        } else {
            tokens.push(atoms[i].clone());
            i += 1;
        }
    }
    tokens
}

#[derive(Default)]
struct Parser {
    circuit: Circuit,
    top: Vec<RawLine>,
    subckts: HashMap<String, Subckt>,
    node_index: HashMap<String, NodeId>,
    names: HashSet<String>,
}

struct Scope<'a> {
    prefix: String,
    ports: &'a HashMap<String, String>,
}

impl Parser {
    fn collect(&mut self, logical: Vec<(usize, String)>) -> Result<()> {
        let mut open: Option<(String, Subckt)> = None;
        for (line, text) in logical {
            let first = text.split_whitespace().next().unwrap_or("");
            let keep = first.eq_ignore_ascii_case(".ic");
            let tokens = tokenize(&text, keep);
            let head = tokens[0].as_str();
            match head {
                ".end" => break,
                ".subckt" => {
                    if open.is_some() {
                        return err(line, "nested .subckt definitions are not supported");
                    }
                    if tokens.len() < 2 {
                        return err(line, "expected `.subckt name node...`");
                    }
                    let ports: Vec<String> = tokens[2..].to_vec();
                    if ports.iter().any(|p| p.contains('=')) {
                        return err(line, "subcircuit parameters are not supported");
                    }
                    open = Some((
                        tokens[1].clone(),
                        Subckt {
                            ports,
                            body: Vec::new(),
                            line,
                        },
                    ));
                }
                ".ends" => match open.take() {
                    Some((name, sub)) => {
                        self.subckts.insert(name, sub);
                    }
                    None => return err(line, "`.ends` without a matching `.subckt`"),
                },
                ".model" => self.model(line, &tokens)?,
                h if h.starts_with('.') => {
                    if open.is_some() {
                        return err(line, format!("directive `{h}` is not allowed in a .subckt"));
                    }
                    self.directive(line, &tokens)?;
                }
                _ => {
                    let raw = RawLine { line, tokens };
                    match open.as_mut() {
                        Some((_, sub)) => sub.body.push(raw),
                        None => self.top.push(raw),
                    }
                }
            }
        }
        if let Some((name, sub)) = open {
            return err(sub.line, format!("`.subckt {name}` is missing `.ends`"));
        }
        Ok(())
    }

    fn model(&mut self, line: usize, t: &[String]) -> Result<()> {
        if t.len() < 3 {
            return err(line, "expected `.model name type [param=value ...]`");
        }
        let kind = match t[2].as_str() {
            "d" => ModelKind::Diode,
            "npn" => ModelKind::Npn,
            "pnp" => ModelKind::Pnp,
            "nmos" => ModelKind::Nmos,
            "pmos" => ModelKind::Pmos,
            other => {
                return err(
                    line,
                    format!("unknown model type `{other}`, expected d, npn, pnp, nmos or pmos"),
                )
            }
        };
        let mut params = BTreeMap::new();
        for tok in &t[3..] {
            let Some((k, v)) = tok.split_once('=') else {
                return err(
                    line,
                    format!("expected `param=value` in .model, found `{tok}`"),
                );
            };
            let Some(v) = parse_value(v) else {
                return err(
                    line,
                    format!("expected a number for model parameter `{k}`, found `{v}`"),
                );
            };
            params.insert(k.to_string(), v);
        }
        let name = t[1].clone();
        if self.circuit.models.contains_key(&name) {
            return err(line, format!("model `{name}` is defined twice"));
        }
        self.circuit
            .models
            .insert(name.clone(), Model { name, kind, params });
        Ok(())
    }

    fn directive(&mut self, line: usize, t: &[String]) -> Result<()> {
        let num = |i: usize, what: &str| -> Result<f64> {
            match t.get(i) {
                None => err(line, format!("`{}` is missing {what}", t[0])),
                Some(s) => parse_value(s).ok_or(ParseError {
                    line,
                    message: format!("expected a number for {what}, found `{s}`"),
                }),
            }
        };
        match t[0].as_str() {
            ".op" => self.circuit.analyses.push(Analysis::Op),
            ".dc" => {
                if t.len() > 5 {
                    return err(line, "only one source sweep is supported in `.dc`");
                }
                if t.len() < 5 {
                    return err(line, "expected `.dc source start stop step`");
                }
                let step = num(4, "the step")?;
                if step == 0.0 {
                    return err(line, "`.dc` step must be nonzero");
                }
                self.circuit.analyses.push(Analysis::Dc {
                    source: t[1].clone(),
                    start: num(2, "the start value")?,
                    stop: num(3, "the stop value")?,
                    step,
                });
            }
            ".tran" => {
                let mut args: Vec<&String> = t[1..].iter().collect();
                let uic = args.last().is_some_and(|a| a.as_str() == "uic");
                if uic {
                    args.pop();
                }
                if args.len() < 2 || args.len() > 4 {
                    return err(
                        line,
                        "expected `.tran tstep tstop [tstart [tmax]] [uic]`",
                    );
                }
                let get = |i: usize, what: &str| -> Result<f64> {
                    parse_value(args[i]).ok_or(ParseError {
                        line,
                        message: format!("expected a number for {what}, found `{}`", args[i]),
                    })
                };
                let tstep = get(0, "tstep")?;
                let tstop = get(1, "tstop")?;
                if tstep <= 0.0 || tstop <= 0.0 {
                    return err(line, "`.tran` tstep and tstop must be positive");
                }
                let tstart = if args.len() > 2 { get(2, "tstart")? } else { 0.0 };
                let tmax = if args.len() > 3 {
                    Some(get(3, "tmax")?)
                } else {
                    None
                };
                self.circuit.analyses.push(Analysis::Tran {
                    tstep,
                    tstop,
                    tstart,
                    tmax,
                    uic,
                });
            }
            ".ac" => {
                if t.len() != 5 {
                    return err(line, "expected `.ac dec|oct|lin points fstart fstop`");
                }
                let sweep = match t[1].as_str() {
                    "dec" => AcSweep::Dec,
                    "oct" => AcSweep::Oct,
                    "lin" => AcSweep::Lin,
                    other => {
                        return err(
                            line,
                            format!("expected dec, oct or lin in `.ac`, found `{other}`"),
                        )
                    }
                };
                let points = num(2, "the point count")?;
                if points < 1.0 || points.fract() != 0.0 {
                    return err(line, "`.ac` point count must be a positive integer");
                }
                let fstart = num(3, "fstart")?;
                let fstop = num(4, "fstop")?;
                if fstart <= 0.0 && sweep != AcSweep::Lin || fstop < fstart {
                    return err(line, "`.ac` needs 0 < fstart <= fstop");
                }
                self.circuit.analyses.push(Analysis::Ac {
                    sweep,
                    points: points as usize,
                    fstart,
                    fstop,
                });
            }
            ".ic" => {
                for tok in &t[1..] {
                    let parsed = tok
                        .strip_prefix("v(")
                        .and_then(|r| r.split_once(")="))
                        .and_then(|(n, v)| parse_value(v).map(|v| (n.to_string(), v)));
                    let Some((node, v)) = parsed else {
                        return err(line, format!("expected `v(node)=value` in .ic, found `{tok}`"));
                    };
                    let id = self.node(&node);
                    self.circuit.initial_conditions.push((id, v));
                }
            }
            ".options" | ".option" => {
                for tok in &t[1..] {
                    let Some((k, v)) = tok.split_once('=') else {
                        return err(line, format!("expected `name=value` in .options, found `{tok}`"));
                    };
                    let Some(v) = parse_value(v) else {
                        return err(line, format!("expected a number for option `{k}`, found `{v}`"));
                    };
                    let o = &mut self.circuit.options;
                    match k {
                        "reltol" => o.reltol = v,
                        "abstol" => o.abstol = v,
                        "vntol" => o.vntol = v,
                        "gmin" => o.gmin = v,
                        _ => {}
                    }
                }
            }
            other => {
                return err(
                    line,
                    format!("unsupported directive `{other}`, expected .model .subckt .ends .op .dc .tran .ac .ic .options or .end"),
                )
            }
        }
        Ok(())
    }

    fn node(&mut self, name: &str) -> NodeId {
        if is_ground(name) {
            return GROUND;
        }
        if self.circuit.nodes.is_empty() {
            self.circuit.nodes.push("0".to_string());
        }
        if let Some(&id) = self.node_index.get(name) {
            return id;
        }
        let id = self.circuit.nodes.len();
        self.circuit.nodes.push(name.to_string());
        self.node_index.insert(name.to_string(), id);
        id
    }

    fn build(mut self) -> Result<Circuit> {
        if self.circuit.nodes.is_empty() {
            self.circuit.nodes.push("0".to_string());
        }
        let top = std::mem::take(&mut self.top);
        let no_ports = HashMap::new();
        let scope = Scope {
            prefix: String::new(),
            ports: &no_ports,
        };
        for raw in &top {
            self.element(raw, &scope, 0)?;
        }
        self.validate()?;
        Ok(self.circuit)
    }

    fn resolve(&mut self, name: &str, scope: &Scope) -> NodeId {
        if is_ground(name) {
            return GROUND;
        }
        if let Some(outer) = scope.ports.get(name) {
            return self.node(outer);
        }
        let full = format!("{}{}", scope.prefix, name);
        self.node(&full)
    }

    fn element(&mut self, raw: &RawLine, scope: &Scope, depth: usize) -> Result<()> {
        let line = raw.line;
        let t = &raw.tokens;
        let name = &t[0];
        let kind_char = name.chars().next().unwrap_or(' ');
        let full_name = format!("{}{}", scope.prefix, name);
        if kind_char == 'x' {
            return self.instance(raw, scope, depth);
        }
        let need = |n: usize, usage: &str| -> Result<()> {
            if t.len() < n {
                err(line, format!("expected `{usage}`"))
            } else {
                Ok(())
            }
        };
        let val = |i: usize, what: &str| -> Result<f64> {
            parse_value(&t[i]).ok_or(ParseError {
                line,
                message: format!("expected a number for {what}, found `{}`", t[i]),
            })
        };
        let kind = match kind_char {
            'r' => {
                need(4, "R name n1 n2 value")?;
                let r = val(3, "the resistance")?;
                if r == 0.0 {
                    return err(line, "resistance must be nonzero");
                }
                ElementKind::Resistor {
                    a: self.resolve(&t[1], scope),
                    b: self.resolve(&t[2], scope),
                    r,
                }
            }
            'c' | 'l' => {
                need(4, "C|L name n1 n2 value [ic=value]")?;
                let v = val(3, "the value")?;
                if v <= 0.0 && kind_char == 'l' || v < 0.0 {
                    return err(line, "capacitance and inductance must be positive");
                }
                let ic = self.ic_param(raw, 4)?;
                let (a, b) = (self.resolve(&t[1], scope), self.resolve(&t[2], scope));
                if kind_char == 'c' {
                    ElementKind::Capacitor { a, b, c: v, ic }
                } else {
                    ElementKind::Inductor { a, b, l: v, ic }
                }
            }
            'v' | 'i' => {
                need(3, "V|I name n+ n- [dc value] [ac mag [phase]] [pulse|sin|pwl(...)]")?;
                let src = self.source(raw)?;
                let (p, n) = (self.resolve(&t[1], scope), self.resolve(&t[2], scope));
                if kind_char == 'v' {
                    ElementKind::VoltageSource { p, n, src }
                } else {
                    ElementKind::CurrentSource { p, n, src }
                }
            }
            'e' | 'g' => {
                need(6, "E|G name n+ n- nc+ nc- gain")?;
                let g = val(5, "the gain")?;
                let (p, n) = (self.resolve(&t[1], scope), self.resolve(&t[2], scope));
                let (cp, cn) = (self.resolve(&t[3], scope), self.resolve(&t[4], scope));
                if kind_char == 'e' {
                    ElementKind::Vcvs { p, n, cp, cn, gain: g }
                } else {
                    ElementKind::Vccs { p, n, cp, cn, gm: g }
                }
            }
            'f' | 'h' => {
                need(5, "F|H name n+ n- vsource gain")?;
                let g = val(4, "the gain")?;
                let ctrl = format!("{}{}", scope.prefix, t[3]);
                let (p, n) = (self.resolve(&t[1], scope), self.resolve(&t[2], scope));
                if kind_char == 'f' {
                    ElementKind::Cccs { p, n, ctrl, gain: g }
                } else {
                    ElementKind::Ccvs { p, n, ctrl, rm: g }
                }
            }
            'd' => {
                need(4, "D name anode cathode model [area]")?;
                self.expect_model(line, &t[3], &[ModelKind::Diode])?;
                let area = if t.len() > 4 { val(4, "the area")? } else { 1.0 };
                ElementKind::Diode {
                    a: self.resolve(&t[1], scope),
                    k: self.resolve(&t[2], scope),
                    model: t[3].clone(),
                    area,
                }
            }
            'q' => {
                need(5, "Q name collector base emitter model [area]")?;
                self.expect_model(line, &t[4], &[ModelKind::Npn, ModelKind::Pnp])?;
                let area = if t.len() > 5 { val(5, "the area")? } else { 1.0 };
                ElementKind::Bjt {
                    c: self.resolve(&t[1], scope),
                    b: self.resolve(&t[2], scope),
                    e: self.resolve(&t[3], scope),
                    model: t[4].clone(),
                    area,
                }
            }
            'm' => {
                need(6, "M name drain gate source bulk model [w=value] [l=value]")?;
                self.expect_model(line, &t[5], &[ModelKind::Nmos, ModelKind::Pmos])?;
                let (mut w, mut l) = (100e-6, 100e-6);
                for tok in &t[6..] {
                    let parsed = tok.split_once('=').and_then(|(k, v)| Some((k, parse_value(v)?)));
                    match parsed {
                        Some(("w", v)) => w = v,
                        Some(("l", v)) => l = v,
                        _ => {
                            return err(
                                line,
                                format!("expected `w=value` or `l=value`, found `{tok}`"),
                            )
                        }
                    }
                }
                if w <= 0.0 || l <= 0.0 {
                    return err(line, "MOSFET w and l must be positive");
                }
                ElementKind::Mosfet {
                    d: self.resolve(&t[1], scope),
                    g: self.resolve(&t[2], scope),
                    s: self.resolve(&t[3], scope),
                    b: self.resolve(&t[4], scope),
                    model: t[5].clone(),
                    w,
                    l,
                }
            }
            other => {
                return err(
                    line,
                    format!("unknown element `{name}` (`{other}`), expected a name starting with R C L V I E G F H D Q M or X"),
                )
            }
        };
        if !self.names.insert(full_name.clone()) {
            return err(line, format!("element `{full_name}` is defined twice"));
        }
        self.circuit.elements.push(Element {
            name: full_name,
            kind,
            line,
        });
        Ok(())
    }

    fn ic_param(&self, raw: &RawLine, from: usize) -> Result<Option<f64>> {
        let mut ic = None;
        for tok in &raw.tokens[from.min(raw.tokens.len())..] {
            match tok.split_once('=') {
                Some(("ic", v)) => {
                    ic = Some(parse_value(v).ok_or(ParseError {
                        line: raw.line,
                        message: format!("expected a number for ic, found `{v}`"),
                    })?)
                }
                _ => return err(raw.line, format!("expected `ic=value`, found `{tok}`")),
            }
        }
        Ok(ic)
    }

    fn expect_model(&self, line: usize, name: &str, kinds: &[ModelKind]) -> Result<()> {
        match self.circuit.models.get(name) {
            None => err(line, format!("model `{name}` is not defined")),
            Some(m) if !kinds.contains(&m.kind) => err(
                line,
                format!(
                    "model `{name}` is a {:?} model, which does not fit this element",
                    m.kind
                ),
            ),
            Some(_) => Ok(()),
        }
    }

    fn source(&self, raw: &RawLine) -> Result<Source> {
        let line = raw.line;
        let t = &raw.tokens;
        let mut src = Source::default();
        let number = |i: usize, what: &str| -> Result<f64> {
            match t.get(i).and_then(|s| parse_value(s)) {
                Some(v) => Ok(v),
                None => err(
                    line,
                    format!(
                        "expected a number for {what}, found `{}`",
                        t.get(i).map(String::as_str).unwrap_or("end of line")
                    ),
                ),
            }
        };
        let numbers_from =
            |i: usize| -> Vec<f64> { t[i..].iter().map_while(|s| parse_value(s)).collect() };
        let mut i = 3;
        while i < t.len() {
            match t[i].as_str() {
                "dc" => {
                    src.dc = Some(number(i + 1, "the DC value")?);
                    i += 2;
                }
                "ac" => {
                    src.ac_mag = number(i + 1, "the AC magnitude")?;
                    i += 2;
                    if let Some(ph) = t.get(i).and_then(|s| parse_value(s)) {
                        src.ac_phase_deg = ph;
                        i += 1;
                    }
                }
                w @ ("pulse" | "sin" | "pwl") => {
                    let args = numbers_from(i + 1);
                    i += 1 + args.len();
                    if let Some(extra) = t.get(i) {
                        if !matches!(extra.as_str(), "dc" | "ac") {
                            return err(
                                line,
                                format!("expected a number in {w}(...), found `{extra}`"),
                            );
                        }
                    }
                    src.wave = Some(waveform(line, w, &args)?);
                }
                s if parse_value(s).is_some() && i == 3 => {
                    src.dc = parse_value(s);
                    i += 1;
                }
                other => {
                    return err(
                        line,
                        format!("expected dc, ac, pulse, sin or pwl, found `{other}`"),
                    )
                }
            }
        }
        Ok(src)
    }

    fn instance(&mut self, raw: &RawLine, scope: &Scope, depth: usize) -> Result<()> {
        let line = raw.line;
        let t = &raw.tokens;
        if t.len() < 2 {
            return err(line, "expected `X name node... subcircuit`");
        }
        let sub_name = t.last().unwrap();
        let Some(sub) = self.subckts.get(sub_name.as_str()) else {
            return err(line, format!("subcircuit `{sub_name}` is not defined"));
        };
        let nodes = &t[1..t.len() - 1];
        if nodes.len() != sub.ports.len() {
            return err(
                line,
                format!(
                    "subcircuit `{sub_name}` has {} ports but the instance gives {}",
                    sub.ports.len(),
                    nodes.len()
                ),
            );
        }
        if depth >= MAX_SUBCKT_DEPTH {
            return err(
                line,
                format!("subcircuit nesting is too deep, `{sub_name}` may recurse"),
            );
        }
        let ports: Vec<String> = sub.ports.clone();
        let body: Vec<(usize, Vec<String>)> = sub
            .body
            .iter()
            .map(|r| (r.line, r.tokens.clone()))
            .collect();
        let mut map = HashMap::new();
        for (port, outer) in ports.iter().zip(nodes) {
            let outer_id = self.resolve(outer, scope);
            let outer_name = self.circuit.nodes[outer_id].clone();
            map.insert(port.clone(), outer_name);
        }
        let inner = Scope {
            prefix: format!("{}{}.", scope.prefix, t[0]),
            ports: &map,
        };
        for (l, tokens) in body {
            self.element(&RawLine { line: l, tokens }, &inner, depth + 1)?;
        }
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        let c = &self.circuit;
        for e in &c.elements {
            if let ElementKind::Cccs { ctrl, .. } | ElementKind::Ccvs { ctrl, .. } = &e.kind {
                match c.element(ctrl).map(|x| &x.kind) {
                    Some(ElementKind::VoltageSource { .. }) => {}
                    _ => {
                        return err(
                            e.line,
                            format!("controlling source `{ctrl}` must be a defined V source"),
                        )
                    }
                }
            }
        }
        Ok(())
    }
}

fn waveform(line: usize, kind: &str, a: &[f64]) -> Result<Waveform> {
    let opt = |i: usize| a.get(i).copied();
    match kind {
        "pulse" => {
            if a.len() < 2 || a.len() > 7 {
                return err(line, "expected `pulse(v1 v2 [td tr tf pw per])`");
            }
            Ok(Waveform::Pulse {
                v1: a[0],
                v2: a[1],
                td: opt(2).unwrap_or(0.0),
                tr: opt(3),
                tf: opt(4),
                pw: opt(5),
                per: opt(6),
            })
        }
        "sin" => {
            if a.len() < 2 || a.len() > 6 {
                return err(line, "expected `sin(vo va [freq td theta phase])`");
            }
            Ok(Waveform::Sin {
                vo: a[0],
                va: a[1],
                freq: opt(2),
                td: opt(3).unwrap_or(0.0),
                theta: opt(4).unwrap_or(0.0),
                phase_deg: opt(5).unwrap_or(0.0),
            })
        }
        _ => {
            if a.len() < 2 || !a.len().is_multiple_of(2) {
                return err(
                    line,
                    "expected `pwl(t1 v1 t2 v2 ...)` with an even count of numbers",
                );
            }
            let pts: Vec<(f64, f64)> = a.chunks(2).map(|c| (c[0], c[1])).collect();
            if pts.windows(2).any(|w| w[1].0 < w[0].0) {
                return err(line, "pwl times must not decrease");
            }
            Ok(Waveform::Pwl(pts))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> Circuit {
        parse(text).unwrap_or_else(|e| panic!("{e}"))
    }

    fn fail(text: &str) -> ParseError {
        parse(text).unwrap_err()
    }

    #[test]
    fn divider_with_comments_and_continuation() {
        let c = ok("divider\n* a comment\nV1 in 0 DC 10 ; trailing\nR1 in out\n+ 1k\nR2 out 0 1K\n.op\n.end\n");
        assert_eq!(c.title, "divider");
        assert_eq!(c.nodes, vec!["0", "in", "out"]);
        assert_eq!(c.elements.len(), 3);
        assert_eq!(c.analyses, vec![Analysis::Op]);
        match &c.element("r1").unwrap().kind {
            ElementKind::Resistor { a, b, r } => {
                assert_eq!((*a, *b, *r), (1, 2, 1000.0));
            }
            k => panic!("{k:?}"),
        }
        assert_eq!(c.element("R1").unwrap().line, 4);
    }

    #[test]
    fn title_is_always_first_line() {
        let c = ok("R1 1 0 1k\nR2 1 0 1k\n");
        assert_eq!(c.title, "R1 1 0 1k");
        assert_eq!(c.elements.len(), 1);
    }

    #[test]
    fn sources_and_waveforms() {
        let c = ok("t\nV1 a 0 DC 1 AC 2 45 PULSE(0 5 1u 1n 1n 5u 10u)\nV2 b 0 SIN(0 1 1k)\nV3 c 0 PWL(0 0 1m 1 2m 0)\nI1 0 d 3m\nR1 a 0 1\nR2 b 0 1\nR3 c 0 1\nR4 d 0 1\n");
        match &c.element("v1").unwrap().kind {
            ElementKind::VoltageSource { src, .. } => {
                assert_eq!(src.dc, Some(1.0));
                assert_eq!(src.ac_mag, 2.0);
                assert_eq!(src.ac_phase_deg, 45.0);
                assert_eq!(
                    src.wave,
                    Some(Waveform::Pulse {
                        v1: 0.0,
                        v2: 5.0,
                        td: 1e-6,
                        tr: Some(1e-9),
                        tf: Some(1e-9),
                        pw: Some(5e-6),
                        per: Some(1e-5)
                    })
                );
            }
            k => panic!("{k:?}"),
        }
        match &c.element("v3").unwrap().kind {
            ElementKind::VoltageSource { src, .. } => {
                assert_eq!(
                    src.wave,
                    Some(Waveform::Pwl(vec![(0.0, 0.0), (1e-3, 1.0), (2e-3, 0.0)]))
                );
            }
            k => panic!("{k:?}"),
        }
        match &c.element("i1").unwrap().kind {
            ElementKind::CurrentSource { src, .. } => assert_eq!(src.dc, Some(3e-3)),
            k => panic!("{k:?}"),
        }
    }

    #[test]
    fn models_devices_and_directives() {
        let c = ok("t\n.model dm D(Is=1e-14 Rs = 10 cjo=1p)\n.model qn NPN (bf=100 vaf=50)\n.model nm NMOS(vto=1 kp=1e-4)\nD1 a 0 dm\nQ1 c b 0 qn\nM1 d g 0 0 nm W=10u L=1u\nC1 a 0 1u IC=2\nL1 a b 1m\n.ic v(a)=1.5 v(b)=0\n.tran 1u 1m 0 10u uic\n.dc V1 0 5 0.1\n.ac dec 10 1 1meg\n.options reltol=1e-4 gmin=1e-13\n.end\n");
        assert_eq!(c.models["dm"].get("rs", 0.0), 10.0);
        assert_eq!(c.models["qn"].kind, ModelKind::Npn);
        match &c.element("m1").unwrap().kind {
            ElementKind::Mosfet { w, l, .. } => assert_eq!((*w, *l), (10e-6, 1e-6)),
            k => panic!("{k:?}"),
        }
        match &c.element("c1").unwrap().kind {
            ElementKind::Capacitor { ic, .. } => assert_eq!(*ic, Some(2.0)),
            k => panic!("{k:?}"),
        }
        assert_eq!(c.initial_conditions.len(), 2);
        assert_eq!(c.options.reltol, 1e-4);
        assert_eq!(c.options.gmin, 1e-13);
        assert_eq!(c.analyses.len(), 3);
        assert_eq!(
            c.analyses[0],
            Analysis::Tran {
                tstep: 1e-6,
                tstop: 1e-3,
                tstart: 0.0,
                tmax: Some(1e-5),
                uic: true
            }
        );
        assert_eq!(
            c.analyses[2],
            Analysis::Ac {
                sweep: AcSweep::Dec,
                points: 10,
                fstart: 1.0,
                fstop: 1e6
            }
        );
    }

    #[test]
    fn controlled_sources() {
        let c = ok("t\nVs a 0 1\nE1 b 0 a 0 2\nG1 c 0 a 0 1m\nF1 d 0 Vs 3\nH1 e 0 Vs 4\nR1 b 0 1\nR2 c 0 1\nR3 d 0 1\nR4 e 0 1\n");
        assert!(
            matches!(c.element("e1").unwrap().kind, ElementKind::Vcvs { gain, .. } if gain == 2.0)
        );
        assert!(
            matches!(c.element("g1").unwrap().kind, ElementKind::Vccs { gm, .. } if gm == 1e-3)
        );
        assert!(
            matches!(&c.element("f1").unwrap().kind, ElementKind::Cccs { ctrl, gain, .. } if ctrl == "vs" && *gain == 3.0)
        );
        assert!(matches!(c.element("h1").unwrap().kind, ElementKind::Ccvs { rm, .. } if rm == 4.0));
    }

    #[test]
    fn subcircuits_flatten_with_hierarchical_names() {
        let text = "t\n.subckt half in out\nR1 in mid 1k\nR2 mid out 1k\nVs mid2 0 0\nF1 0 mid Vs 1\n.ends\nV1 a 0 1\nX1 a b half\nX2 b 0 half\n";
        let c = ok(text);
        let names: Vec<&str> = c.elements.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"x1.r1") && names.contains(&"x2.r2"));
        assert!(c.nodes.contains(&"x1.mid".to_string()));
        assert!(c.nodes.contains(&"x2.mid".to_string()));
        match &c.element("x1.r1").unwrap().kind {
            ElementKind::Resistor { a, b, .. } => {
                assert_eq!(c.nodes[*a], "a");
                assert_eq!(c.nodes[*b], "x1.mid");
            }
            k => panic!("{k:?}"),
        }
        match &c.element("x2.r2").unwrap().kind {
            ElementKind::Resistor { a, b, .. } => {
                assert_eq!(c.nodes[*a], "x2.mid");
                assert_eq!(c.nodes[*b], "0");
            }
            k => panic!("{k:?}"),
        }
        match &c.element("x1.f1").unwrap().kind {
            ElementKind::Cccs { ctrl, .. } => assert_eq!(ctrl, "x1.vs"),
            k => panic!("{k:?}"),
        }
    }

    #[test]
    fn nested_subcircuits() {
        let c = ok("t\n.subckt inner a b\nR1 a b 1\n.ends\n.subckt outer a b\nX1 a m inner\nX2 m b inner\n.ends\nX9 p q outer\nV1 p 0 1\nR9 q 0 1\n");
        assert!(c.element("x9.x1.r1").is_some());
        assert!(c.element("x9.x2.r1").is_some());
        assert!(c.nodes.contains(&"x9.m".to_string()));
    }

    #[test]
    fn recursion_is_rejected() {
        let e = fail("t\n.subckt loop a\nX1 a loop\n.ends\nX1 n loop\n");
        assert!(e.message.contains("too deep"), "{e}");
    }

    #[test]
    fn errors_carry_line_numbers_and_expectations() {
        let e = fail("t\nR1 a 0 1k\nR2 a 0 abc\n");
        assert_eq!(e.line, 3);
        assert!(
            e.message.contains("expected a number for the resistance"),
            "{e}"
        );
        assert_eq!(e.to_string().split(':').next(), Some("line 3"));

        let e = fail("t\nR1 a 0\n");
        assert_eq!(e.line, 2);
        assert!(e.message.contains("expected `R name n1 n2 value`"), "{e}");

        let e = fail("t\nD1 a 0 nomodel\n");
        assert!(e.message.contains("not defined"), "{e}");

        let e = fail("t\n.model q NPN\nD1 a 0 q\n");
        assert!(e.message.contains("does not fit"), "{e}");

        let e = fail("t\nR1 a 0 1\nR1 b 0 1\n");
        assert_eq!(e.line, 3);
        assert!(e.message.contains("defined twice"), "{e}");

        let e = fail("t\nF1 a 0 Vmissing 1\n");
        assert!(e.message.contains("controlling source"), "{e}");

        let e = fail("t\n.subckt s a\nR1 a 0 1\n");
        assert!(e.message.contains("missing `.ends`"), "{e}");

        let e = fail("t\n.tran 1u\n");
        assert!(e.message.contains(".tran tstep tstop"), "{e}");

        let e = fail("t\nZ1 a 0 1\n");
        assert!(e.message.contains("unknown element"), "{e}");

        let e = fail("t\n.foo\n");
        assert!(e.message.contains("unsupported directive"), "{e}");

        let e = fail("t\nX1 a b nothere\n");
        assert!(e.message.contains("not defined"), "{e}");
    }

    #[test]
    fn end_stops_parsing_and_gnd_is_ground() {
        let c = ok("t\nR1 a gnd 1\n.end\nR2 zzz 0 1\n");
        assert_eq!(c.elements.len(), 1);
        assert_eq!(c.nodes, vec!["0", "a"]);
    }
}
