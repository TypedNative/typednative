//! Standalone native authority algebra; no sockets, resolver, or runtime embedding.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn run(mode: &str) {
    let scratch = Scratch::new(&format!("net_policy_{mode}"));
    let policy = include_str!("../src/net_policy.c");
    let source = scratch.path().join("policy.c");
    std::fs::write(&source, format!("{PRELUDE}\n{policy}\n{SUITE}")).unwrap();
    let exe = scratch.path().join(if cfg!(windows) {
        "policy.exe"
    } else {
        "policy"
    });
    let mut clang = Command::new("clang");
    clang.args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-O2"]);
    clang.arg(&source).arg("-o").arg(&exe);
    if !cfg!(windows) {
        clang.arg("-pthread");
    }
    let built = clang
        .output()
        .expect("clang required for native policy tests");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let mut child = Command::new(exe)
        .arg(mode)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run native policy suite");
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            let _ = child.wait();
            panic!("native policy timed out: {mode}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{mode}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn root_validates_and_keeps_ephemeral_binds() {
    run("root");
}
#[test]
fn operation_unions_intersect_across_ancestors() {
    run("algebra");
}
#[test]
fn canonical_numeric_addresses_and_port_ranges() {
    run("numeric");
}
#[test]
fn wildcard_and_dual_stack_grants_are_per_layer() {
    run("wildcard");
}
#[test]
fn snapshots_own_rules_and_release_deep_ancestry() {
    run("lifetime");
}
#[test]
fn allocation_failure_preserves_parent_and_existing_rules() {
    run("failure");
}
#[test]
fn concurrent_clones_keep_effective_policy_alive() {
    run("concurrent");
}

const PRELUDE: &str = r#"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <stdio.h>
#include <stdatomic.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif
enum { NE_INVALID=1, NE_STATE=2, NE_DENIED=13, NE_OTHER=99 };
static int last_error;
static int64_t tn_net_fail(int e) { last_error=e; return -NE_OTHER; }
static atomic_long live, freed;
static long fail_after = -1;
static void* policy_alloc(size_t n) {
    if (fail_after == 0) return NULL;
    if (fail_after > 0) --fail_after;
    void* p = malloc(n);
    if (p) atomic_fetch_add(&live, 1);
    return p;
}
static void policy_free(void* p) {
    if (p) { atomic_fetch_sub(&live, 1); atomic_fetch_add(&freed, 1); }
    free(p);
}
#define malloc policy_alloc
#define free policy_free
"#;

const SUITE: &str = r#"
#undef malloc
#undef free
#define EQ(expr, want) do { int64_t got_=(expr); int64_t want_=(want); if (got_ != want_) { fprintf(stderr,"line %d: %s got %lld want %lld\n",__LINE__,#expr,(long long)got_,(long long)want_); exit(1); } } while(0)
#define YES(expr) do { if (!(expr)) { fprintf(stderr,"line %d: %s\n",__LINE__,#expr); exit(1); } } while(0)
static const uint8_t v4[16]={127,0,0,1}, other4[16]={127,0,0,2}, zero[16]={0};
static const uint8_t v6[16]={0xfe,0x80,0,0,0,0,0,0,0,0,0,0,0,0,0,1};
static const uint8_t mapped[16]={0,0,0,0,0,0,0,0,0,0,255,255,127,0,0,1};
static int64_t fresh(int64_t parent, int64_t resolve) {
    int64_t h=tn_net_policy_new(parent,resolve); YES(h>0); return h;
}
static void root(void) {
    for (int op=1;op<=4;op++) {
        EQ(tn_net_policy_check(0,op,v4,4,443,0,0),0);
        EQ(tn_net_policy_check(0,op,v6,6,65535,UINT32_MAX,0),0);
        EQ(tn_net_policy_check(0,op,NULL,4,443,0,0),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,v4,5,443,0,0),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,v4,4,65536,0,0),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,v4,4,-1,0,0),-NE_INVALID);
    }
    EQ(tn_net_policy_check(0,2,zero,4,0,0,0),0);
    EQ(tn_net_policy_check(0,3,zero,6,0,0,1),0);
    EQ(tn_net_policy_check(0,1,zero,4,1,0,0),-NE_INVALID);
    EQ(tn_net_policy_check(0,4,zero,6,1,0,0),-NE_INVALID);
    EQ(tn_net_policy_check(0,5,NULL,0,0,0,0),0);
    EQ(tn_net_policy_check(0,5,v4,4,1,0,0),-NE_INVALID);
    EQ(tn_net_policy_check(0,0,v4,4,1,0,0),-NE_INVALID);
    EQ(tn_net_policy_check(0,6,v4,4,1,0,0),-NE_INVALID);
    EQ(tn_net_policy_check(0,2,v4,4,1,0,2),-NE_INVALID);
    EQ(tn_net_policy_clone(0),0); EQ(tn_net_policy_release(0),0);
    EQ(tn_net_policy_new(-1,0),-NE_INVALID);
    EQ(tn_net_policy_new(0,2),-NE_INVALID);
    EQ(tn_net_policy_new(0,-1),-NE_INVALID);
    EQ(tn_net_policy_clone(-1),-NE_INVALID);
    EQ(tn_net_policy_release(-1),-NE_INVALID);
    EQ(tn_net_policy_check(-1,1,v4,4,1,0,0),-NE_INVALID);
    EQ(tn_net_policy_add(0,1,v4,4,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_add(-1,1,v4,4,0,1,2),-NE_INVALID);
}
static void algebra(void) {
    int64_t deny=fresh(0,0);
    for(int op=1;op<=4;op++) EQ(tn_net_policy_check(deny,op,v4,4,443,0,0),-NE_DENIED);
    EQ(tn_net_policy_check(deny,5,NULL,0,0,0,0),-NE_DENIED);
    int64_t dchild=fresh(deny,1);
    EQ(tn_net_policy_add(dchild,1,v4,4,0,1,65535),0);
    EQ(tn_net_policy_check(dchild,1,v4,4,443,0,0),-NE_DENIED);
    EQ(tn_net_policy_check(dchild,5,NULL,0,0,0,0),-NE_DENIED);
    EQ(tn_net_policy_release(deny),0); EQ(tn_net_policy_release(dchild),0);
    int64_t p=fresh(0,1);
    EQ(tn_net_policy_add(p,1,v4,4,0,10,20),0);
    EQ(tn_net_policy_add(p,1,other4,4,0,30,40),0);
    int64_t c=fresh(p,1);
    EQ(tn_net_policy_add(c,1,v4,4,0,15,25),0);
    EQ(tn_net_policy_add(c,1,other4,4,0,1,65535),0);
    EQ(tn_net_policy_add(c,2,zero,4,0,1,65535),0);
    EQ(tn_net_policy_check(c,1,v4,4,15,0,0),0);
    EQ(tn_net_policy_check(c,1,v4,4,20,0,0),0);
    EQ(tn_net_policy_check(c,1,v4,4,14,0,0),-NE_DENIED);
    EQ(tn_net_policy_check(c,1,v4,4,21,0,0),-NE_DENIED);
    EQ(tn_net_policy_check(c,1,other4,4,35,0,0),0);
    EQ(tn_net_policy_check(c,2,v4,4,35,0,0),-NE_DENIED);
    EQ(tn_net_policy_check(c,5,NULL,0,0,0,0),0);
    EQ(tn_net_policy_check(p,1,v4,4,10,0,0),0);
    int64_t n=fresh(p,0);
    EQ(tn_net_policy_check(n,5,NULL,0,0,0,0),-NE_DENIED);
    EQ(tn_net_policy_release(n),0); EQ(tn_net_policy_release(p),0); EQ(tn_net_policy_release(c),0);
    for(int op=1;op<=4;op++) {
        int64_t h=fresh(0,0); EQ(tn_net_policy_add(h,op,v4,4,0,1,65535),0);
        for(int actual=1;actual<=4;actual++) EQ(tn_net_policy_check(h,actual,v4,4,443,0,0),actual==op?0:-NE_DENIED);
        EQ(tn_net_policy_check(h,5,NULL,0,0,0,0),-NE_DENIED); EQ(tn_net_policy_release(h),0);
    }
}
static void numeric(void) {
    int64_t h=fresh(0,0); uint8_t bad[16]; memcpy(bad,v4,16); bad[15]=1;
    EQ(tn_net_policy_add(h,1,bad,4,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_check(0,1,bad,4,1,0,0),-NE_INVALID);
    for(int op=1;op<=4;op++) {
        EQ(tn_net_policy_add(h,op,v4,4,1,1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,v6,6,-1,1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,v6,6,INT64_C(4294967296),1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,zero,6,1,1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,mapped,6,1,1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,NULL,4,0,1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,v4,3,0,1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,v4,4,0,0,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,v4,4,0,-1,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,v4,4,0,3,2),-NE_INVALID);
        EQ(tn_net_policy_add(h,op,v4,4,0,1,65536),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,v4,4,1,1,0),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,v6,6,1,-1,0),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,v6,6,1,INT64_C(4294967296),0),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,zero,6,1,1,0),-NE_INVALID);
        EQ(tn_net_policy_check(0,op,mapped,6,1,1,0),-NE_INVALID);
    }
    EQ(tn_net_policy_add(h,0,v4,4,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_add(h,5,NULL,0,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_add(h,1,zero,4,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_add(h,4,zero,6,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_add(h,1,v4,4,0,1,65535),0);
    EQ(tn_net_policy_add(h,4,mapped,6,0,7,7),0);
    EQ(tn_net_policy_add(h,1,v6,6,UINT32_MAX,9,9),0);
    EQ(tn_net_policy_check(h,1,mapped,6,1,0,0),0);
    EQ(tn_net_policy_check(h,1,mapped,6,65535,0,0),0);
    const uint8_t original_mapped[16]={0,0,0,0,0,0,0,0,0,0,255,255,127,0,0,1};
    YES(!memcmp(mapped,original_mapped,16));
    EQ(tn_net_policy_check(h,4,v4,4,7,0,0),0);
    EQ(tn_net_policy_check(h,4,v4,4,8,0,0),-NE_DENIED);
    EQ(tn_net_policy_check(h,1,v6,6,9,UINT32_MAX,0),0);
    EQ(tn_net_policy_check(h,1,v6,6,9,0,0),-NE_DENIED);
    EQ(tn_net_policy_check(h,1,v6,6,9,1,0),-NE_DENIED);
    uint8_t translated[16]={0,0x64,0xff,0x9b,0,0,0,0,0,0,0,0,127,0,0,1};
    EQ(tn_net_policy_check(h,1,translated,6,1,0,0),-NE_DENIED);
    EQ(tn_net_policy_release(h),0);
}
static void wildcard(void) {
    for(int op=2;op<=3;op++) {
        int64_t p=fresh(0,0);
        EQ(tn_net_policy_add(p,op,zero,6,0,100,200),0);
        EQ(tn_net_policy_add(p,op,zero,4,0,150,250),0);
        int64_t c=fresh(p,0);
        EQ(tn_net_policy_add(c,op,zero,6,0,1,65535),0);
        EQ(tn_net_policy_check(c,op,zero,6,175,0,1),-NE_DENIED);
        EQ(tn_net_policy_check(p,op,zero,6,175,0,1),0);
        EQ(tn_net_policy_release(c),0);
        c=fresh(p,0);
        EQ(tn_net_policy_add(c,op,zero,6,0,1,65535),0);
        EQ(tn_net_policy_add(c,op,zero,4,0,1,65535),0);
        EQ(tn_net_policy_check(c,op,zero,6,175,0,1),0);
        EQ(tn_net_policy_check(c,op,zero,6,125,0,1),-NE_DENIED);
        EQ(tn_net_policy_check(c,op,zero,6,125,0,0),0);
        EQ(tn_net_policy_check(c,op,v6,6,175,42,0),0);
        EQ(tn_net_policy_check(c,op,v4,4,175,0,0),0);
        EQ(tn_net_policy_check(c,op,zero,6,0,0,1),-NE_DENIED);
        EQ(tn_net_policy_check(c,op,zero,4,0,0,0),-NE_DENIED);
        EQ(tn_net_policy_release(c),0);
        c=fresh(p,0);
        EQ(tn_net_policy_add(c,op,v6,6,42,175,175),0);
        EQ(tn_net_policy_add(c,op,v4,4,0,175,175),0);
        EQ(tn_net_policy_check(c,op,v6,6,175,42,0),0);
        EQ(tn_net_policy_check(c,op,v6,6,175,43,0),-NE_DENIED);
        EQ(tn_net_policy_check(c,op,zero,6,175,0,0),-NE_DENIED);
        EQ(tn_net_policy_check(c,op,zero,4,175,0,0),-NE_DENIED);
        EQ(tn_net_policy_release(c),0); EQ(tn_net_policy_release(p),0);
        p=fresh(0,0); EQ(tn_net_policy_add(p,op,zero,6,0,175,175),0);
        c=fresh(p,0); EQ(tn_net_policy_add(c,op,zero,6,0,175,175),0);
        EQ(tn_net_policy_add(c,op,zero,4,0,175,175),0);
        EQ(tn_net_policy_check(c,op,zero,6,175,0,1),-NE_DENIED);
        EQ(tn_net_policy_release(p),0); EQ(tn_net_policy_release(c),0);
    }
}
static void lifetime(void) {
    long before=atomic_load(&freed);
    uint8_t input[16]; memcpy(input,v4,16);
    int64_t p=fresh(0,1); EQ(tn_net_policy_add(p,4,input,4,0,443,443),0);
    memset(input,0,16);
    int64_t c=fresh(p,1); EQ(tn_net_policy_add(c,4,v4,4,0,443,443),0);
    EQ(tn_net_policy_add(p,4,other4,4,0,443,443),-NE_INVALID);
    int64_t udp=tn_net_policy_clone(c); EQ(udp,c);
    EQ(atomic_load(&live),4);
    EQ(tn_net_policy_add(c,4,other4,4,0,443,443),-NE_INVALID);
    EQ(tn_net_policy_release(p),0); EQ(tn_net_policy_release(c),0);
    EQ(tn_net_policy_check(udp,4,v4,4,443,0,0),0);
    EQ(tn_net_policy_check(udp,4,other4,4,443,0,0),-NE_DENIED);
    EQ(tn_net_policy_release(udp),0); EQ(atomic_load(&live),0);
    EQ(atomic_load(&freed)-before,4);
    p=fresh(0,0);
    EQ(tn_net_policy_clone(p),p); EQ(tn_net_policy_release(p),0);
    EQ(tn_net_policy_add(p,1,v4,4,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_release(p),0);
    p=fresh(0,0);
    EQ(tn_net_policy_check(p,1,v4,4,1,0,0),-NE_DENIED);
    EQ(tn_net_policy_add(p,1,v4,4,0,1,2),-NE_INVALID);
    EQ(tn_net_policy_release(p),0);
    before=atomic_load(&freed);
    int64_t h=0;
    for(int i=0;i<100000;i++) { int64_t next=fresh(h,1); EQ(tn_net_policy_release(h),0); h=next; }
    EQ(tn_net_policy_check(h,5,NULL,0,0,0,0),0);
    EQ(tn_net_policy_release(h),0); EQ(atomic_load(&live),0);
    EQ(atomic_load(&freed)-before,100000);
}
static void failure(void) {
    int64_t p=fresh(0,1); EQ(tn_net_policy_add(p,1,v4,4,0,1,10),0);
    long count=atomic_load(&live), frees=atomic_load(&freed);
    fail_after=0; EQ(tn_net_policy_new(p,1),-NE_OTHER); EQ(last_error,ENOMEM);
    EQ(atomic_load(&live),count); EQ(atomic_load(&freed),frees);
    fail_after=-1;
    EQ(tn_net_policy_add(p,1,other4,4,0,1,10),0);
    int64_t c=fresh(p,1);
    EQ(tn_net_policy_add(c,1,v4,4,0,1,5),0);
    count=atomic_load(&live); fail_after=0;
    EQ(tn_net_policy_add(c,1,other4,4,0,1,5),-NE_OTHER); EQ(last_error,ENOMEM);
    EQ(atomic_load(&live),count); fail_after=-1;
    EQ(tn_net_policy_check(c,1,v4,4,3,0,0),0);
    EQ(tn_net_policy_check(c,1,other4,4,3,0,0),-NE_DENIED);
    EQ(tn_net_policy_release(p),0); EQ(tn_net_policy_release(c),0);
    EQ(atomic_load(&live),0);
}
#ifdef _WIN32
static DWORD WINAPI worker(LPVOID arg)
#else
static void* worker(void* arg)
#endif
{
    int64_t h=(int64_t)(intptr_t)arg;
    for(int i=0;i<20000;i++) {
        int64_t c=tn_net_policy_clone(h); EQ(c,h);
        EQ(tn_net_policy_check(c,1,v4,4,443,0,0),0);
        EQ(tn_net_policy_check(c,1,other4,4,443,0,0),-NE_DENIED);
        EQ(tn_net_policy_release(c),0);
    }
    EQ(tn_net_policy_release(h),0); return 0;
}
static void concurrent(void) {
    int64_t p=fresh(0,0); EQ(tn_net_policy_add(p,1,v4,4,0,443,443),0);
    int64_t h=fresh(p,0); EQ(tn_net_policy_add(h,1,v4,4,0,443,443),0);
    EQ(tn_net_policy_release(p),0);
#ifdef _WIN32
    HANDLE threads[8];
    for(int i=0;i<8;i++) { threads[i]=CreateThread(NULL,0,worker,(void*)(intptr_t)tn_net_policy_clone(h),0,NULL); YES(threads[i]); }
    EQ(tn_net_policy_release(h),0);
    EQ(WaitForMultipleObjects(8,threads,TRUE,INFINITE),WAIT_OBJECT_0);
    for(int i=0;i<8;i++) YES(CloseHandle(threads[i]));
#else
    pthread_t threads[8];
    for(int i=0;i<8;i++) EQ(pthread_create(&threads[i],NULL,worker,(void*)(intptr_t)tn_net_policy_clone(h)),0);
    EQ(tn_net_policy_release(h),0);
    for(int i=0;i<8;i++) EQ(pthread_join(threads[i],NULL),0);
#endif
    EQ(atomic_load(&live),0);
}
int main(int argc, char** argv) {
    YES(argc==2);
    if(!strcmp(argv[1],"root")) root();
    else if(!strcmp(argv[1],"algebra")) algebra();
    else if(!strcmp(argv[1],"numeric")) numeric();
    else if(!strcmp(argv[1],"wildcard")) wildcard();
    else if(!strcmp(argv[1],"lifetime")) lifetime();
    else if(!strcmp(argv[1],"failure")) failure();
    else if(!strcmp(argv[1],"concurrent")) concurrent();
    else return 2;
    EQ(atomic_load(&live),0); return 0;
}
"#;
