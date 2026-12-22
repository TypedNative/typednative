// Run from the project root with TN_TEST_TN pointing to the built compiler.
// Pass --matrix for -O0 and -O2 with and without GC, or --emit DIR for a Linux bundle.
// Compare the public TypedNative API with Node's Intl, independent of the generator.
const fs = require("node:fs");
const path = require("node:path");
const cp = require("node:child_process");
const tags = ["pt-BR","pt-PT","en-GB","en-US","es-ES","fr-FR","de-DE"];
const widths = ["long","short","narrow"];
const units = ["year","quarter","month","week","day","hour","minute","second"];
const numbers = [-2,-1,0,1,2,3,1.5,12345];
const counts = [0,0.1,1,1.5,2,3,4,11,12,13,21,22,23,101,112,1000000,-2];
const cap = s => s[0].toUpperCase() + s.slice(1);
const src = [`import std.locale as locale;
import std.time as time;
import std.context;
import std.stdio;
import alloc.string as text;

function emit(write out: stdio.Stdout, move value: text.String): void {
    try out.write_bytes(value.as_slice().as_bytes()) else { return; };
    println("");
}

function show(write out: stdio.Stdout, move value: Result<text.String, locale.FormatError>): void {
    let got = try value else { println("error"); return; };
    emit(write out, move got);
}

function category(c: locale.PluralCategory): void {
    match (c) {
        .One => { println("one"); },
        .Two => { println("two"); },
        .Few => { println("few"); },
        .Many => { println("many"); },
        .Zero => { println("zero"); },
        .Other => { println("other"); },
    }
}

function check(write out: stdio.Stdout, read region: locale.Locale): void {
    let ns: [f64; ${numbers.length}] = [${numbers.map(n=>n.toFixed(1)).join(", ")}];
    let counts: [f64; ${counts.length}] = [${counts.map(n=>n.toFixed(1)).join(", ")}];`];
const entries = [];
function sample(code, fn) {
    src.push("    " + code);
    entries.push(fn);
}
for (const style of widths) {
    for (const numeric of ["always","auto"]) {
        const fmt = "region.relative_time_format().style(." + cap(style) + ").numeric(." + cap(numeric) + ")";
        for (const unit of units) {
            sample("for n of ns { show(write out, " + fmt + ".format(n, ." + cap(unit) + ")); }",
                tag => numbers.map(n => new Intl.RelativeTimeFormat(tag,{style,numeric}).format(n,unit)));
        }
    }
    for (const type of ["unit","conjunction","disjunction"]) {
        const fmt = "region.list_format().style(." + cap(style) + ").kind(." + cap(type) + ")";
        for (const items of [["azul","verde"],["azul","verde","hijos"],["uno","dos","tres","ocho"]]) {
            sample("emit(write out, " + fmt + ".format(" + JSON.stringify(items) + "));",
                tag => [new Intl.ListFormat(tag,{style,type}).format(items)]);
        }
    }
}
for (const style of [...widths,"digital"]) {
    sample("emit(write out, region.duration_format().style(." + cap(style) + ").format(time.Duration(90123004005006)));",
        tag => [new Intl.DurationFormat(tag,{style}).format({days:1,hours:1,minutes:2,seconds:3,milliseconds:4,microseconds:5,nanoseconds:6})]);
}
for (const type of ["cardinal","ordinal"]) {
    const fmt = "region.plural_rules().kind(." + cap(type) + ")";
    sample("for n of counts { category(" + fmt + ".select(n)); }",
        tag => counts.map(n => new Intl.PluralRules(tag,{type}).select(n)));
    sample("for n of counts { category(" + fmt + ".select_range(n, 1.0)); }",
        tag => counts.map(n => new Intl.PluralRules(tag,{type}).selectRange(n,1)));
}
src.push("}", "function main(ctx: std.context.ProcessContext): void {", "    let write out = ctx.stdio.stdout();");
for (const t of tags) src.push("    check(write out, locale.format(." + cap(t.replace("-","")) + "));");
src.push("}");
// Cross compilation can run the same comparisons on a Linux target without Node.
if (process.argv[2] === "--emit") {
    const output = process.argv[3];
    const expected = tags.flatMap(tag => entries.flatMap(fn => fn(tag)));
    fs.writeFileSync(path.join(output, "intl.tn"), src.join("\n"));
    fs.writeFileSync(path.join(output, "intl.expected"), expected.join("\n") + "\n");
    console.log("Intl reference", process.versions.icu, process.versions.cldr, expected.length);
    process.exit(0);
}
const dir = fs.mkdtempSync(path.join(process.env.CARGO_TARGET_DIR || "target","intl-check-"));
fs.writeFileSync(path.join(dir,"main.tn"),src.join("\n"));
const exe = path.resolve(dir, process.platform === "win32" ? "probe.exe" : "probe");
const configs = process.argv.includes("--matrix")
    ? [["-O0"], ["-O0","--no-gc"], ["-O2"], ["-O2","--no-gc"]]
    : [["-O2","--no-gc"]];
for (const flags of configs) {
    cp.execFileSync(process.env.TN_TEST_TN,["build","--backend","llvm",...flags,"main.tn","-o",exe],{cwd:dir,stdio:"inherit"});
    const got = cp.execFileSync(exe,[],{encoding:"utf8",env:{...process.env,TN_GC_THRESHOLD:"1"}})
        .replaceAll("\r\n","\n").trimEnd().split("\n");
    let i=0, bad=0;
    for(const tag of tags) for(const fn of entries) for(const expected of fn(tag)) {
        if(got[i] !== expected && bad++ < 20) console.error(tag,i,JSON.stringify(got[i]),"expected",JSON.stringify(expected));
        i++;
    }
    console.log({flags,expected:i,actual:got.length,mismatches:bad});
    if(bad || got.length !== i) process.exitCode=1;
}
