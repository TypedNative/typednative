# Design da Linguagem — Ajustes v0.2.1

> **Arquivo:** `docs/design/design-adjust.md` (renomeado de `desing_adjust.md` na
> consolidação de `docs/design/`)  
> **Base:** `design_v0.2.md`  
> **Status:** Draft arquitetural consolidado  
> **Objetivo:** incorporar as decisões tomadas após a v0.2 antes do início da Fase 1.
>
> **Atualização (2026-09-14).** Este documento foi parcialmente **superado** por
> `docs/design/interfaces-inheritance-dispatch.md` e
> `docs/design/class-memory-model.md`, que introduzem interfaces nominais,
> `class`/`extends`, `extension`, UFCS/chamadas de método, `virtual`/`override`,
> dispatch estático e dinâmico, e overloads explícitos. Em particular, as
> afirmações de que traits/interfaces, `impl`, method lookup e virtual dispatch
> ficam fora do MVP (§3 tabela, §42, §53, §55) **não valem mais**; a ordem das
> fases 24–29 também foi revisada (ver `docs/plans/README.md` e
> `docs/plans/CHANGELOG.md`). Onde houver conflito, valem
> `docs/plans/*` e `docs/design/*`.

---

# 1. Visão

A linguagem busca um meio-termo entre:

- a ergonomia e liberdade superficial do TypeScript;
- a previsibilidade e segurança de linguagens de sistemas;
- sem exigir que o usuário modele todo o programa ao redor de um borrow checker rígido.

O princípio central permanece:

> **O programador expressa intenção e requisitos semânticos; o compilador escolhe uma implementação segura e, quando possível, eficiente.**

E:

> **A segurança é obrigatória; a estratégia de memória não.**

A linguagem não será “TypeScript nativo”, nem “Rust com sintaxe TypeScript”. Ela terá semântica própria.

---

# 2. Modelo conceitual principal

A linguagem passa a separar explicitamente quatro dimensões:

```text
TYPE
"o que este valor é?"

ACCESS
"o que este binding pode fazer com o valor?"

STORAGE
"como e por quanto tempo este valor permanece vivo?"

ABI / REPRESENTATION
"como o valor é fisicamente representado e passado?"
```

Essa separação evita que detalhes de backend contaminem a semântica.

Exemplo:

```text
Value:
    Type:       User
    Access:     Read
    Storage:    Heap + Traced
    ABI:        pointer
```

Outro backend poderia representar o mesmo `read User` de outra forma sem alterar a linguagem.

---

# 3. Decisões arquiteturais consolidadas do MVP

| Área | Decisão |
|---|---|
| Tipagem | estática e forte |
| Inferência | local, expandida progressivamente |
| Nullability | explícita |
| Truthiness | não existe implicitamente |
| Ownership | transferível por `move` |
| Partial moves | fora do MVP |
| Move do MVP | whole-local |
| Acesso | `read`, `write`, `move` |
| Lifetimes | NLL/last-use desde a primeira implementação útil de `read/write` |
| Erros recuperáveis | `Result<T, E>` |
| Exceptions | sem unwind no MVP |
| Panic | abort inicialmente |
| Generics | monomorphization |
| `share` | fora do MVP |
| GC | tracing, non-moving, stop-the-world, mark-and-sweep |
| Roots GC | conservative stack/register scanning inicialmente |
| Heap GC | tracing preciso via type metadata |
| GC fallback | permitido no modo padrão |
| Strict memory | `--strict-memory` |
| Managed opt-in | keyword `managed` reservado |
| ARC | fora do MVP |
| Regions | após owned heap/GC básico |
| Backend inicial | C opcional como bootstrap/reference backend |
| Backend principal | LLVM |
| MLIR | posterior/opcional |
| Methods | semantic core baseado em free functions/UFCS |
| Traits / `impl` | fora do MVP |
| `for...of` | MVP |
| `for...in` | MVP |
| `for move` | deferido |
| `if let` / `while let` | MVP |
| Iterator protocol genérico | deferido |

---

# 4. Type

`Type` responde:

> **Que valor é este e quais operações fazem sentido para ele?**

Tipos fundamentais:

```text
bool
i8 / i16 / i32 / i64
u8 / u16 / u32 / u64
f32 / f64
char
string
void
```

Tipos compostos progressivos:

```text
struct
enum
tuple
array
slice
function
optional
Result
generic
```

Exemplo:

```ts
let age = 30;
```

inferência:

```text
age: i32
```

Isto é inválido:

```ts
age = "30";
```

---

# 5. Nullability

Ausência de valor faz parte do tipo.

```ts
let user: User? = findUser(id);
```

`User` e `User?` são semanticamente diferentes.

Não existe `null/undefined` implícito em qualquer referência.

---

# 6. Sem truthiness implícita

`if` comum exige `bool`.

Inválido:

```ts
if 1 {
}

if "hello" {
}

if user {
}
```

Válido:

```ts
if (user.active) {
}
```

Extração/refinement usa `if let`, não truthiness.

---

# 7. Access

Os modos de intenção do MVP são:

```text
read
write
move
```

Eles não determinam diretamente a representação ABI.

## 7.1 `read`

```ts
function inspect(read user: User): void {
    print(user.name);
}
```

Contrato:

- pode observar;
- não pode modificar através daquele acesso;
- não recebe ownership;
- múltiplos readers podem coexistir quando não conflitantes.

Importante:

```text
read != &T obrigatório
```

O backend pode representar um `read` por pointer, register, by-value trivial copy, handle ou outra representação equivalente.

## 7.2 `write`

```ts
function rename(write user: User, name: string): void {
    user.name = name;
}
```

Contrato:

- permite modificação;
- exige exclusividade lógica sobre o estado mutável correspondente;
- acessos conflitantes não podem coexistir.

GC não torna um conflito de `write` válido.

## 7.3 `move`

```ts
function consume(move file: File): void {
    file.close();
}
```

`move` transfere ownership.

```ts
let file = File.open("data.txt");
consume(move file);
file.read(); // erro
```

---

# 8. Whole-local move no MVP

A primeira implementação só permite mover o binding inteiro.

Permitido:

```ts
let user = User(...);
let move owner = user;
```

Fora do MVP:

```ts
let move name = user.name;
print(user.age);
```

Partial moves exigiriam drop flags, partially initialized aggregates, reinitialization rules, pattern partial ownership e CFG merge states mais complexos.

---

# 9. ABI / Representation não faz parte de Access

O código:

```ts
function inspect(read value: Vec3) {}
```

não significa automaticamente “passar `*Vec3`”.

O lowering pode decidir:

```text
primitive/trivial small value → registers/by-value
large aggregate read          → address/reference
write                         → address/reference normalmente
move                          → ABI apropriada ao tipo
```

A semântica permanece a mesma.

---

# 10. Bindings

```ts
let user = User();

let read view = user;
let write editor = user;
let move owner = user;
```

Parâmetros:

```ts
function inspect(read user: User) {}
function modify(write user: User) {}
function consume(move user: User) {}
```

---

# 11. Non-Lexical Lifetimes

`read/write` só entram após CFG + liveness + last-use.

```ts
let read view = user;
print(view);

let write editor = user;
editor.name = "Daniel";
```

O lifetime de `view` termina no último uso, não no fim lexical do bloco.

Não é necessário implementar Polonius no MVP; uma análise data-flow inicial é suficiente.

---

# 12. Conflitos de acesso

## Read + Read

```ts
let read a = user;
let read b = user;
```

válido.

## Read + Write sem sobreposição

```ts
let read a = user;
print(a);

let write b = user;
b.name = "Daniel";
```

válido.

## Read + Write com sobreposição

```ts
let read a = user;
let write b = user;

print(a);
b.name = "Daniel";
```

inválido se ambos acessam o mesmo estado.

## Move + acesso ativo

```ts
let read view = user;
let move owner = user;
print(view);
```

inválido.

---

# 13. Alias analysis

A análise será incremental.

### Nível 1
- binding identity;
- fields conhecidos;
- ownership direto.

### Nível 2
- nested fields;
- aggregates;
- handles/references;
- field-sensitive aliasing.

### Nível 3
- interprocedural effects;
- alias sets sofisticados.

Casos não prováveis no MVP podem ser rejeitados conservadoramente em vez de introduzir comportamento inseguro.

---

# 14. Storage

Storage possui duas dimensões distintas.

## Location

```text
stack
heap
static
```

## Lifetime strategy

```text
local
owned
region
traced
```

Possível futuro:

```text
reference-counted
```

Combinações:

```text
Stack + Local
Heap + Owned
Heap + Region
Heap + Traced
Static + Static
```

---

# 15. `managed`

`managed` será reservado desde o lexer do MVP.

Ele representa uma **constraint/preferência de Storage**, não um tipo.

Conceitualmente:

```ts
let managed state = State();
```

significa:

```text
Type:       State
Access:     Owner
Storage:    Managed/Traced
```

Não:

```ts
let state: Managed<State>;
```

A ordem sintática final de combinações como `let managed read value = ...` ainda pode mudar, mas o conceito fica reservado desde o início.

---

# 16. GC fallback

## Modo padrão

O compilador pode selecionar storage traced quando não houver estratégia estática suficientemente geral.

```text
note:
`state` escapes through returned closure.

selected storage:
Heap + Traced
```

## Strict memory

```bash
lang build --strict-memory
```

proíbe fallback GC implícito.

---

# 17. GC inicial

```text
collection:
    tracing mark-and-sweep

movement:
    non-moving

scheduling:
    stop-the-world

root discovery:
    conservative stack/register scan

heap traversal:
    precise metadata-driven tracing
```

---

# 18. Root model

## Stack e registers

Inicialmente conservadores.

Um valor que pareça apontar para um objeto managed pode mantê-lo vivo.

Possível consequência:

```text
false positive
    ↓
objeto vive além do necessário
```

Isso é aceitável no MVP.

## Managed heap

Preciso.

Cada type layout informa quais fields contêm referências managed.

```text
TypeMetadata<Node> {
    size
    alignment
    traced_fields = [
        offset(parent),
        offset(children)
    ]
}
```

Isso permite migrar futuramente para precise stack maps sem redesenhar o heap.

---

# 19. Managed → Local

Um objeto managed não pode reter uma referência para storage com lifetime menor.

```text
Managed A
   │
   └────► Local B
```

Storage Analysis deve:

1. promover `B`, quando permitido;
2. copiar um value type, quando semanticamente equivalente;
3. rejeitar.

Em `--strict-memory`, promoção implícita pode ser proibida.

---

# 20. Storage Analysis

```text
MIR
 │
 ├─ Liveness / Last-use
 ├─ Ownership Analysis
 ├─ Access Analysis
 ├─ Escape Analysis
 ├─ Alias Analysis
 │
 └─ Storage Analysis
```

Responsabilidades:

- stack vs heap;
- local vs owned vs traced;
- escapes;
- managed/local boundary;
- promoções;
- explicações para `--explain-memory`.

---

# 21. Errors

Erros recuperáveis usam:

```text
Result<T, E>
```

```ts
function load(path: string): Result<Data, IOError> {
    ...
}

let data = load("data.bin")?;
```

Sem unwind no MVP.

---

# 22. Panic

Inicialmente:

```text
panic → abort
```

Isso evita landing pads, cleanup durante unwind, partially moved unwind state e integração prematura com foreign exceptions.

---

# 23. Conditional binding: `if let`

A linguagem terá conditional/refutable bindings.

Forma básica:

```ts
if (let user = findUser(id)) {
    print(user.name);
}
```

Para um `T?`, essa forma é açúcar para “se contém valor, criar binding refinado; caso contrário, não executar o bloco”.

A expressão à direita é avaliada uma única vez.

---

# 24. Semântica padrão de `if let`

O binding padrão é de **leitura**, não move implícito.

```ts
let user: User? = findUser(id);

if (let found = user) {
    print(found.name);
}

print(user); // continua válido
```

Conceitualmente:

```text
if (let read found = user)
```

Para temporários:

```ts
if (let found = findUser(id)) {
    print(found.name);
}
```

o compilador mantém o temporary scrutinee vivo durante o branch, e `found` possui um acesso `read` ao payload.

---

# 25. `if let write`

Quando semanticamente válido:

```ts
if (let write user = maybeUser) {
    user.name = "Daniel";
}
```

Isso fornece acesso mutável ao payload sem movê-lo para fora do container.

---

# 26. `if let move`

Não faz parte do MVP inicial.

```ts
if (let move user = maybeUser) {
}
```

para um Optional/Result armazenado significaria mover apenas o payload e deixar o container em algum estado parcialmente consumido.

Será revisitado junto com partial moves e consuming patterns.

---

# 27. Patterns de `if let`

Para `Optional`:

```ts
if (let user = maybeUser) {
}
```

é shorthand conveniente.

Para `Result`:

```ts
if (let Ok(data) = load()) {
    process(data);
}

if (let Err(error) = load()) {
    print(error);
}
```

Outros enums exigem pattern explícito.

---

# 28. `while let`

Também faz parte do MVP.

```ts
while (let item = queue.pop()) {
    process(item);
}
```

Outro exemplo:

```ts
while (let token = lexer.next()) {
    parse(token);
}
```

Semântica:

```text
evaluate RHS once per iteration
        ↓
pattern matches?
   ├─ yes → execute body
   └─ no  → exit loop
```

---

# 29. Narrowing e `if let`

Narrowing não modifica ownership.

```ts
let value: unknown = receive();

if (value is User) {
    print(value.name);
}
```

representa apenas refinement.

`if let` combina pattern match + binding + type refinement, mas continua sem move implícito.

---

# 30. Loops do MVP

O MVP terá:

```text
while
loop
for...of
for...in
break
continue
while let
```

O C-style `for(;;)` fica fora inicialmente.

---

# 31. `while`

```ts
while (condition) {
    ...
}
```

`condition` deve ser `bool`.

---

# 32. `loop`

```ts
loop {
    if (done) {
        break;
    }
}
```

Representa loop não condicional explícito.

---

# 33. `for...of`

`for...of` percorre **valores**.

```ts
for user of users {
    print(user.name);
}
```

O acesso padrão é `read`.

Conceitualmente:

```ts
for read user of users {
    print(user.name);
}
```

Isso não consome implicitamente a coleção.

---

# 34. `for write ... of`

Mutação precisa ser explícita:

```ts
for write user of users {
    user.active = true;
}
```

Requer que:

- a coleção permita acesso mutável;
- não existam aliases conflitantes;
- o elemento possa receber `write`.

---

# 35. `for move ... of`

Deferido.

```ts
for move user of users {
    consume(user);
}
```

implica consuming iteration e potencial estado parcialmente consumido da coleção.

Será projetado junto com partial moves, consuming iterators e container state semantics.

---

# 36. `for...in`

`for...in` percorre **índices ou chaves**.

Array/Slice:

```ts
for index in users {
    print(index);
}
```

Map futuro:

```ts
for key in usersById {
    print(key);
}
```

---

# 37. `for...in` não é reflection

Ao contrário de JavaScript:

```ts
struct User {
    name: string;
    age: i32;
}

for field in user {
}
```

é erro, a menos que `User` explicitamente implemente algum protocolo futuro de key iteration.

Struct fields não são enumerados automaticamente.

---

# 38. Collections iteráveis no início

Antes de traits/interfaces genéricos, o compilador conhece built-ins.

Inicialmente:

```text
for...of:
    Array
    Slice
    Range

for...in:
    Array
    Slice
```

Quando `Map` entrar:

```text
for...of Map → values
for...in Map → keys
```

---

# 39. Iterator protocol

Não entra no MVP inicial.

A sintaxe `for value of collection` fica estável.

No início, o compilador resolve built-ins. No futuro, custom types poderão implementar um protocolo de iteração sem mudar a sintaxe de uso.

---

# 40. HIR lowering de loops

AST preserva:

```text
ForOf
ForIn
While
Loop
WhileLet
```

HIR resolve a estratégia de iteração.

```ts
for value of values {
    process(value);
}
```

pode ser lowered conceitualmente para:

```text
index = 0

while index < len(values) {
    value = ReadElement values[index]
    process(value)
    index += 1
}
```

MIR recebe CFG explícito; não precisa conhecer a sintaxe superficial de `for`.

---

# 41. HIR lowering de `if let`

Source:

```ts
if (let user = findUser(id)) {
    print(user.name);
}
```

HIR conceitual:

```text
tmp = findUser(id)

match tmp {
    Some(payload) =>
        bind read user = payload
        execute branch

    None =>
        skip
}
```

MIR recebe discriminant test, success block, failure block e access lifetime.

---

# 42. Methods

O semantic core do MVP será baseado em funções livres/UFCS.

```ts
rename(write user, "Daniel");
```

Forma UFCS possível:

```ts
User.rename(write user, "Daniel");
```

Method-call syntax:

```ts
user.rename("Daniel");
```

pode ser adicionada posteriormente como açúcar.

Não haverá inicialmente `impl`, traits, virtual dispatch ou complex method lookup.

Fields continuam normalmente:

```ts
user.name
```

---

# 43. Generics

Generics serão monomorfizados.

```ts
function identity<T>(value: T): T {
    return value;
}
```

pode gerar:

```text
identity_i32
identity_User
```

Isso mantém layouts concretos conhecidos para stack allocation, heap allocation, GC metadata, LLVM e FFI.

---

# 44. MIR

MIR continua sendo o IR central para CFG, ownership, access, liveness, escape, storage e drops.

```text
bb0:
    StorageLive %user
    %user = Call User.new

    %view = ReadAccess %user
    Call print(%view)
    EndAccess %view

    %editor = WriteAccess %user
    StoreField %editor.name, "Daniel"
    EndAccess %editor

    Drop %user
    StorageDead %user
    Return
```

---

# 45. MIR e loops

Um `for...of` já lowered chega ao MIR como CFG.

```text
bb_init:
    %index = 0
    goto bb_test

bb_test:
    %len = Len %users
    %cond = Lt %index, %len
    branch %cond, bb_body, bb_exit

bb_body:
    %item = ReadElement %users, %index
    Call process(%item)
    %index = Add %index, 1
    goto bb_test

bb_exit:
    ...
```

Isso permite usar a mesma infraestrutura de liveness, access analysis, escape analysis e drop insertion.

---

# 46. MIR e `while let`

Exemplo conceitual:

```text
bb_test:
    %tmp = Call queue.pop
    %tag = Discriminant %tmp
    branch IsSome(%tag), bb_body, bb_exit

bb_body:
    %item = ReadPayload %tmp
    Call process(%item)
    Drop %tmp
    goto bb_test

bb_exit:
    Drop %tmp
```

Detalhes finais dependem do layout de Optional.

---

# 47. MIR verifier

Deve validar:

- use-after-move;
- double drop;
- dangling access;
- read/write conflicts;
- write/write conflicts;
- active access during move;
- invalid managed/local edge;
- invalid drop obligation;
- invalid CFG ownership merge;
- invalid pattern payload access.

---

# 48. Backend C de bootstrap

Um backend C simples é recomendado inicialmente como bootstrap, debugging e differential testing.

```text
MIR
 ├── C backend
 └── LLVM backend
```

Ele não deve carregar semântica.

Nunca:

```text
AST → C
```

Como arquitetura principal:

```text
AST → HIR → MIR → C
```

---

# 49. LLVM

LLVM será o backend principal.

```text
MIR
 ↓
LLVM IR
 ↓
LLVM
 ↓
Native
```

---

# 50. MLIR

Fora do MVP.

Será avaliado apenas quando houver demanda real por SIMD, GPU, loop transformations, tensor/array optimization, domain-specific lowering ou múltiplos níveis de IR.

---

# 51. Compiler pipeline ajustado

```text
SOURCE
  │
  ▼
Lexer
  │
  ▼
Parser
  │
  ▼
AST
  │
  ▼
Name Resolution
  │
  ▼
Type Checking
  │
  ▼
HIR
  │
  ▼
CFG Construction
  │
  ▼
MIR
  │
  ├── Liveness / Last-use
  ├── Ownership Analysis
  ├── Access Analysis
  ├── Escape Analysis
  ├── Alias Analysis
  └── Storage Analysis
  │
  ▼
MIR Verifier
  │
  ├─────────────┐
  ▼             ▼
C Backend    LLVM Backend
  │             │
clang         LLVM
  │             │
  └──────┬──────┘
         ▼
      Native
```

---

# 52. Roadmap ajustado

## Fase 1 — Lexer / Parser / AST

Já reservar/parsing de:

```text
let
read
write
move
managed

if
else
if let

while
while let
loop

for
of
in

break
continue

Ok
Err
```

Objetivo: source spans confiáveis, AST estável e bons diagnostics.

## Fase 2 — Name Resolution

- lexical scopes;
- symbol IDs;
- shadowing rules;
- loop-local bindings;
- conditional bindings.

## Fase 3 — Type System

- primitives;
- structs;
- Optional;
- Result;
- bool-only conditions;
- local inference;
- `unknown`;
- narrowing;
- pattern type checking.

## Fase 4 — HIR

Desugar/resolver:

- `if let`;
- `while let`;
- `for...of`;
- `for...in`;
- Optional shorthand;
- Result patterns.

## Fase 5 — CFG

Fundamental para loops, `break`, `continue`, `if let` e `while let`.

## Fase 6 — MIR

- temporaries;
- basic blocks;
- branches;
- loop backedges;
- access ops;
- storage markers;
- source locations.

## Fase 7 — Backend C básico

Opcional, mas recomendado como primeiro codegen funcional.

## Fase 8 — LLVM backend básico

Primeiro backend principal.

## Fase 9 — Whole-local move

- move;
- use-after-move;
- drop obligation transfer.

## Fase 10 — Liveness / Last-use

Base para NLL.

## Fase 11 — `read` / `write`

- non-lexical access lifetime;
- direct conflict checking.

## Fase 12 — Access Analysis

- read/read;
- read/write;
- write/write;
- move/access.

## Fase 13 — Loop access semantics

Adicionar `for read` e `for write`. `for move` continua fora.

## Fase 14 — Escape Analysis

- returns;
- closures;
- aggregates;
- globals/statics.

## Fase 15 — Storage Analysis

Inicialmente `Stack + Local` e `Heap + Owned`.

## Fase 16 — Owned Heap

- allocation;
- deterministic free;
- drop.

## Fase 17 — Closures

Primeiro grande stress test de lifetime + storage.

## Fase 18 — GC non-moving

- conservative roots;
- precise heap metadata;
- mark;
- sweep;
- safe points.

## Fase 19 — Automatic GC Fallback

Promoção explicável para `Heap + Traced`.

## Fase 20 — `managed` + Strict Memory

- explicit managed constraint;
- `--strict-memory`;
- remediation diagnostics.

## Fase 21 — Regions / Arenas

- RegionId;
- bulk lifetime;
- region escape validation.

## Fase 22 — Generics Monomorphized

- generic HIR;
- substitutions;
- specialization cache;
- concrete layout.

## Fase 23 — Alias Analysis Avançado

- field-sensitive;
- interprocedural effects.

## Fase 24 — Traits / Iterator protocol

Custom types passam a poder participar de `for...of`/`for...in`.

## Fase 25 — Partial / consuming moves

Reavaliar em conjunto:

```ts
if (let move value = optional)
for move value of collection
let move field = object.field
```

## Fase 26 — Tooling / Optimization / MLIR Evaluation

- formatter;
- LSP;
- profiler;
- optimizations;
- MLIR se necessário.

---

# 53. Testes fundamentais adicionais

## Bool-only `if`

```ts
if 10 {
}
```

compile-fail.

## `if let` Optional

```ts
let user: User? = findUser(id);

if (let found = user) {
    print(found.name);
}

print(user);
```

não consome `user`.

## `if let write`

```ts
let user: User? = findUser(id);

if (let write found = user) {
    found.name = "Daniel";
}
```

modifica o payload quando presente.

## `while let`

```ts
while (let item = queue.pop()) {
    process(item);
}
```

RHS é reavaliado a cada iteração.

## `for...of`

```ts
for value of values {
    print(value);
}

print(values);
```

não consome `values`.

## `for write...of`

```ts
for write value of values {
    value.enabled = true;
}
```

exige acesso mutável válido.

## `for...in`

```ts
for index in values {
    print(index);
}
```

produz índices.

## Struct `for...in`

```ts
for field in user {
}
```

compile-fail no MVP.

## Partial move

```ts
let move name = user.name;
```

compile-fail no MVP.

---

# 54. Invariantes adicionais

1. `for...of` padrão nunca move implicitamente.
2. `if let` padrão nunca move implicitamente.
3. `while let` padrão nunca move implicitamente.
4. `for write` exige write access real.
5. `if let write` exige write access real.
6. `for...in` não implica reflection.
7. temporary de `if let` vive pelo menos até o fim do branch de sucesso.
8. temporary de `while let` vive apenas durante a iteração correspondente.
9. patterns não podem esconder partial move no MVP.
10. lowering para C/LLVM não altera Access semantics.

---

# 55. Questões mantidas abertas

Ainda não estão congelados:

- sintaxe exata final de `managed`;
- range syntax (`0..10`, `0..=10`, outra);
- C-style `for`;
- method-call sugar;
- trait syntax;
- iterator protocol final;
- partial move semantics;
- consuming iterator semantics;
- map type/API;
- destructuring completo;
- match expression completo;
- moving GC;
- precise LLVM stack maps;
- async;
- concurrency model;
- reflection;
- ABI pública estável.

---

# 56. Mudanças da v0.2 para este ajuste

1. `Type × Access × Storage` passou a incluir explicitamente `ABI / Representation`.
2. `read/write` não determinam pointer vs by-value.
3. Whole-local move foi confirmado para o MVP.
4. Partial moves foram explicitamente adiados.
5. `managed` passa a ser keyword reservada desde a Fase 1.
6. `managed` é Storage, não Type.
7. GC roots iniciais são conservadores em stack/registers.
8. Heap tracing é preciso via metadata.
9. `while`, `loop`, `break`, `continue` entram no MVP.
10. `for...of` entra no MVP.
11. `for...in` entra no MVP.
12. `for...of` usa `read` por padrão.
13. `for write...of` é suportado.
14. `for move...of` é adiado.
15. `for...in` representa índices/chaves, nunca reflection automática.
16. Iterator protocol customizado é adiado até traits/interfaces.
17. `if let` entra no MVP.
18. `while let` entra no MVP.
19. Conditional bindings usam `read` por padrão.
20. `if let write` é permitido.
21. `if let move` é adiado junto com partial moves.
22. Conditions comuns continuam estritamente `bool`.
23. Methods/traits continuam fora do semantic core inicial.
24. Backend C é formalizado como bootstrap/reference backend opcional.
25. C e LLVM partem do mesmo MIR.

---

# 57. Norte atualizado

```text
                              SOURCE
                                 │
                                 ▼
                               AST
        ┌────────────────────────┼───────────────────────┐
        │                        │                       │
     if/let                   loops                 declarations
   while/let             for-of / for-in
        └────────────────────────┼───────────────────────┘
                                 ▼
                       Semantic Frontend
                  ┌──────────────┴───────────────┐
                  ▼                              ▼
             Type System                  Name Resolution
                  └──────────────┬───────────────┘
                                 ▼
                                HIR
                 ┌───────────────┼────────────────┐
                 ▼               ▼                ▼
          pattern lowering   loop lowering    access intent
                 └───────────────┼────────────────┘
                                 ▼
                                CFG
                                 │
                                 ▼
                                MIR
                                 │
      ┌──────────────────────────┼──────────────────────────┐
      ▼                          ▼                          ▼
   Liveness                  Ownership                   Escape
  / Last-use                  Analysis                   Analysis
      │                          │                          │
      └─────────────┬────────────┴─────────────┬────────────┘
                    ▼                          ▼
             Access Analysis              Alias Analysis
                    └────────────┬─────────────┘
                                 ▼
                          Storage Analysis
                                 │
                 ┌───────────────┼───────────────┐
                 ▼               ▼               ▼
           Stack + Local    Heap + Owned    Heap + Traced
                                 │               │
                                 └───────┬───────┘
                                         ▼
                                  MIR Verifier
                                         │
                              ┌──────────┴──────────┐
                              ▼                     ▼
                         C Reference            LLVM IR
                           Backend                  │
                              │                     ▼
                            clang                 LLVM
                              │                     │
                              └──────────┬──────────┘
                                         ▼
                                      Native
```

---

# 58. Contrato resumido da linguagem

```text
Type
    define o que o valor é.

Access
    define o que o binding pode fazer.

Storage
    define como o valor permanece vivo.

ABI / Representation
    define como o backend concretiza o valor.
```

E:

```text
if / while
    trabalham com bool.

if let / while let
    trabalham com pattern + binding + refinement.

for...of
    percorre valores.

for...in
    percorre índices/chaves.

read
    observa.

write
    modifica.

move
    transfere ownership.

managed
    restringe/solicita storage gerenciado.
```

A meta continua sendo permitir uma sintaxe direta e familiar sem transformar detalhes de implementação em obrigações constantes para o usuário.
