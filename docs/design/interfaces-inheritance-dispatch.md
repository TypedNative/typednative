# Design de Tipos, Interfaces, Herança, Extensões e Dispatch

## 1. Objetivo

Este documento formaliza a proposta para associação de comportamento a
tipos, contratos, herança e polimorfismo da linguagem.

A ideia central é separar conceitos que em outras linguagens
frequentemente compartilham a mesma construção sintática:

``` text
extends     -> herança/subtipagem entre classes
implements  -> conformidade explícita com um contrato
extension      -> adição de comportamento a um tipo existente
interface   -> definição de contrato
```

A linguagem deve preservar uma sintaxe familiar a TypeScript, Java e C#,
mas com semântica adequada a uma linguagem nativa, incluindo controle
explícito sobre `read`, `write` e `move`, static dispatch quando
possível e dynamic dispatch quando necessário.

------------------------------------------------------------------------

## 2. Interfaces

Uma `interface` define um contrato de comportamento.

``` ts
interface Printable {
    function print(read self): void;
}
```

A interface não representa, por padrão:

-   armazenamento de estado;
-   layout físico do objeto;
-   herança de campos;
-   uma implementação concreta.

Ela especifica operações que um tipo deve fornecer.

Os modificadores de acesso fazem parte do contrato:

``` ts
interface Renderer {
    function render(write self, read frame: Frame): void;
}
```

Portanto, uma implementação não pode arbitrariamente fortalecer os
requisitos de acesso.

Por exemplo:

``` ts
Mesh implements Renderer {
    function render(move self, read frame: Frame): void {
        // ERRO
    }
}
```

A interface permite uma chamada com `write`, enquanto a implementação
exigiria `move`, consumindo o valor. Isso viola o contrato.

------------------------------------------------------------------------

## 3. `implements`

`implements` declara explicitamente que um tipo satisfaz uma interface.

``` ts
struct User {
    name: string;
}

User implements Printable {
    function print(read self): void {
        print(self.name);
    }
}
```

A relação é:

``` text
User
  |
  +-- implements --> Printable
```

Isso significa:

> `User` promete satisfazer o contrato `Printable`.

Não significa que `User` herda estado ou layout de `Printable`.

### 3.1 Conformidade nominal

Diferentemente do TypeScript estrutural, a proposta inicial utiliza
conformidade explícita.

Isto:

``` ts
interface Printable {
    function print(read self): void;
}

struct User {
    name: string;
}

extension User {
    function print(read self): void {
        print(self.name);
    }
}
```

não torna automaticamente `User` um `Printable`.

É necessário declarar:

``` ts
User implements Printable {
    function print(read self): void {
        print(self.name);
    }
}
```

A intenção passa a fazer parte do programa e pode ser verificada pelo
compilador.

------------------------------------------------------------------------

## 4. `extends`

`extends` representa herança/subtipagem entre classes.

``` ts
class Animal {
    name: string;
}

class Dog extends Animal {
    breed: string;
}
```

A relação é:

``` text
Dog <: Animal
```

Portanto:

``` ts
function inspect(read animal: Animal) {
    ...
}

let dog = Dog();

inspect(dog);
```

é válido porque um `Dog` pode ser utilizado onde um `Animal` é esperado.

`extends` pode envolver:

-   subtipagem;
-   herança de estado;
-   herança de comportamento;
-   inicialização da classe-base;
-   eventualmente virtual dispatch.

### 4.1 Herança simples

Para evitar complexidade de layout, ABI e resolução de métodos, uma
classe deve possuir no máximo uma classe-base.

Permitido:

``` ts
class Dog extends Animal implements Printable, Serializable {
    ...
}
```

Não permitido:

``` ts
class Chimera extends Animal, Machine {
    ...
}
```

Regra:

``` text
class
  -> 0 ou 1 classe-base
  -> 0 ou N interfaces
```

Isso evita problemas clássicos de herança múltipla, incluindo diamond
inheritance.

------------------------------------------------------------------------

## 5. Interfaces também podem usar `extends`

Interfaces podem compor e refinar contratos.

``` ts
interface Printable {
    function print(read self): void;
}

interface Serializable {
    function serialize(read self): string;
}

interface Persistable extends Printable, Serializable {
    function save(write self): Result<void, IOError>;
}
```

Conceitualmente:

``` text
Persistable
├── Printable
│   └── print()
├── Serializable
│   └── serialize()
└── save()
```

Um tipo que implementa `Persistable` deve satisfazer o contrato
completo.

``` ts
User implements Persistable {
    function print(read self): void {
        ...
    }

    function serialize(read self): string {
        ...
    }

    function save(write self): Result<void, IOError> {
        ...
    }
}
```

------------------------------------------------------------------------

## 6. `extension`

`extension` adiciona comportamento associado a um tipo sem criar uma
relação de herança ou conformidade.

``` ts
extension User {
    function rename(write self, name: string): void {
        self.name = name;
    }

    function display(read self): void {
        print(self.name);
    }
}
```

Uso:

``` ts
user.rename("Daniel");
user.display();
```

Mas:

``` text
extension User
```

não significa:

``` text
User extends X
```

nem:

``` text
User implements X
```

`extension` é essencialmente um mecanismo de organização e associação de
funções.

Idealmente, ele pode ser removido durante lowering para HIR.

Por exemplo:

``` ts
extension User {
    function rename(write self, name: string) {
        ...
    }
}
```

pode ser representado semanticamente como uma função associada:

``` text
Function rename
  receiver: User
  receiver_access: write
  parameters:
    name: string
```

------------------------------------------------------------------------

## 7. UFCS e chamadas de método

A linguagem pode manter uma semântica uniforme entre funções e métodos.

``` ts
function rename(write user: User, name: string) {
    user.name = name;
}
```

Pode ser chamada como:

``` ts
rename(user, "Daniel");
```

e, quando a resolução permitir:

``` ts
user.rename("Daniel");
```

A sintaxe:

``` ts
user.rename("Daniel")
```

não precisa introduzir uma categoria completamente diferente de chamada
no compilador.

Ela pode ser resolvida no HIR para uma função/método associado com
receiver.

Isso combina naturalmente com:

``` ts
function inspect(read self: User);
function modify(write self: User);
function consume(move self: User);
```

e:

``` ts
user.inspect();
user.modify();
user.consume();
```

O modo do receiver continua sendo semanticamente relevante:

``` text
read  -> observação
write -> mutação/exclusividade
move  -> transferência/consumo
```

------------------------------------------------------------------------

## 8. `class` versus `struct`

Uma possível divisão inicial é:

``` text
struct
  -> agregado/value-oriented type
  -> sem herança de estado
  -> pode implementar interfaces
  -> pode receber extensions

class
  -> reference/entity-oriented type
  -> pode estender uma classe
  -> pode implementar interfaces
  -> pode receber extensions
```

Exemplo com `struct`:

``` ts
struct Circle {
    radius: f32;
}

Circle implements Drawable {
    function draw(read self): void {
        ...
    }
}
```

Exemplo com `class`:

``` ts
class Widget {
    visible: bool;
}

class Button extends Widget implements Drawable {
    ...
}
```

Ambos podem satisfazer interfaces, mas somente `class` participa da
hierarquia de herança de classes.

A definição exata de value/reference semantics de `struct` e `class`
ainda deve ser formalizada junto ao modelo de Storage e ABI.

------------------------------------------------------------------------

# 9. Static Dispatch

Static dispatch ocorre quando o compilador sabe, em compile time, qual
implementação será chamada.

``` ts
let dog = Dog();

dog.bark();
```

Se o tipo concreto é conhecido:

``` text
dog: Dog
```

o compilador pode resolver diretamente:

``` text
Dog.bark
```

Conceitualmente:

``` text
CALL Dog.bark
```

Não existe busca de implementação em runtime.

## 9.1 Benefícios

Static dispatch facilita:

-   inlining;
-   constant propagation;
-   dead-code elimination;
-   especialização;
-   análise interprocedural;
-   otimizações específicas do tipo;
-   remoção de abstrações.

Por isso deve ser preferido quando o tipo concreto é conhecido.

------------------------------------------------------------------------

# 10. Dynamic Dispatch

Dynamic dispatch ocorre quando a implementação chamada depende do tipo
concreto conhecido somente em runtime.

Considere:

``` ts
class Animal {
    virtual function speak(read self): void {
        print("Animal");
    }
}

class Dog extends Animal {
    override function speak(read self): void {
        print("Dog");
    }
}

class Cat extends Animal {
    override function speak(read self): void {
        print("Cat");
    }
}
```

Agora:

``` ts
function makeSpeak(read animal: Animal) {
    animal.speak();
}
```

é possível chamar:

``` ts
makeSpeak(Dog());
makeSpeak(Cat());
```

Dentro de `makeSpeak`, o tipo estático é:

``` text
Animal
```

mas o objeto real pode ser:

``` text
Dog
Cat
Horse
...
```

Logo, o programa precisa selecionar a implementação correta em runtime.

``` text
Animal reference
      |
      +--> Dog --> Dog.speak()
```

ou:

``` text
Animal reference
      |
      +--> Cat --> Cat.speak()
```

Essa seleção é dynamic dispatch.

------------------------------------------------------------------------

## 11. Vtables para classes

Uma implementação possível de dynamic dispatch de classes utiliza uma
virtual method table (`vtable`).

Exemplo conceitual:

``` text
Dog vtable
┌────────────────────┐
│ speak -> Dog.speak │
│ walk  -> Animal.walk
└────────────────────┘
```

``` text
Cat vtable
┌────────────────────┐
│ speak -> Cat.speak │
│ walk  -> Animal.walk
└────────────────────┘
```

Um objeto pode carregar direta ou indiretamente uma referência para sua
vtable:

``` text
Dog object
┌──────────────────┐
│ vtable ----------+----> Dog vtable
│ Animal fields    │
│ Dog fields       │
└──────────────────┘
```

Então:

``` ts
animal.speak();
```

pode ser reduzido conceitualmente para:

``` text
function = animal.vtable.speak
CALL function(animal)
```

Essa é uma indirect call.

A representação física final é uma decisão do backend/ABI e não precisa
fazer parte da semântica visível da linguagem.

------------------------------------------------------------------------

# 12. `virtual` e `override`

Nem todo método deve necessariamente usar dynamic dispatch.

A proposta é tornar virtualidade explícita.

``` ts
class Animal {
    virtual function speak(read self): void {
        print("Animal");
    }

    function name(read self): string {
        return self.name;
    }
}
```

`speak` participa do mecanismo virtual.

`name`, por padrão, pode permanecer estaticamente resolvido.

Uma subclasse sobrescreve explicitamente:

``` ts
class Dog extends Animal {
    override function speak(read self): void {
        print("Dog");
    }
}
```

Isso permite ao compilador detectar erros.

``` ts
class Dog extends Animal {
    override function speek(read self): void {
        ...
    }
}
```

pode produzir:

``` text
error: no compatible virtual method `speek` exists in `Animal`
```

### Regra inicial

``` text
function
    -> static dispatch por padrão

virtual function
    -> participa de dynamic dispatch

override function
    -> substitui uma implementação virtual herdada
```

------------------------------------------------------------------------

# 13. Dynamic Dispatch de interfaces

Interfaces também podem exigir dynamic dispatch.

``` ts
interface Drawable {
    function draw(read self): void;
}
```

Tipos diferentes:

``` ts
Circle implements Drawable {
    function draw(read self): void {
        ...
    }
}

Button implements Drawable {
    function draw(read self): void {
        ...
    }
}
```

Agora:

``` ts
function render(read value: Drawable) {
    value.draw();
}
```

`value` pode representar diferentes tipos concretos.

Uma representação possível é:

``` text
Drawable
┌─────────────────┐
│ data -----------+----> objeto concreto
│ methods --------+----> implementation table
└─────────────────┘
```

Para um `Circle`:

``` text
data
 |
 +----> Circle

methods
 |
 +----> Circle implements Drawable
          |
          +--> draw -> Circle.draw
```

Então:

``` ts
value.draw();
```

pode ser reduzido conceitualmente para:

``` text
value.methods.draw(value.data)
```

Essa tabela é semelhante conceitualmente a:

-   trait-object vtables em Rust;
-   interface tables em Go;
-   witness tables em Swift;
-   vtables em modelos OO tradicionais.

A linguagem não precisa expor essa representação diretamente.

------------------------------------------------------------------------

# 14. Interfaces e Generics

A diferença entre uma interface como valor e uma interface como
constraint genérica é importante.

## Interface como valor

``` ts
function render(read value: Drawable) {
    value.draw();
}
```

O tipo concreto pode ser desconhecido em runtime.

Portanto:

``` text
Drawable
   |
   +--> dynamic dispatch
```

é uma implementação natural.

## Interface como generic constraint

``` ts
function render<T: Drawable>(read value: T) {
    value.draw();
}
```

Se generics são monomorfizados, o compilador cria especializações:

``` text
render<Circle>
render<Button>
```

Então:

``` text
render<Circle>
    -> Circle.draw

render<Button>
    -> Button.draw
```

Isso permite static dispatch.

A distinção é:

``` text
function render(read value: Drawable)
    -> tipo concreto potencialmente desconhecido
    -> dynamic dispatch

function render<T: Drawable>(read value: T)
    -> tipo concreto conhecido na especialização
    -> static dispatch
```

Essa diferença deve ser preservada no HIR/MIR para que o backend possa
otimizar adequadamente.

------------------------------------------------------------------------

# 15. Coleções heterogêneas

Dynamic dispatch permite coleções contendo diferentes implementações da
mesma interface.

``` ts
let objects: Drawable[] = [
    Circle(),
    Button(),
    Image()
];

for object of objects {
    object.draw();
}
```

Cada elemento pode possuir um tipo concreto diferente.

``` text
Drawable[]
├── Circle  -> Circle.draw
├── Button  -> Button.draw
└── Image   -> Image.draw
```

A chamada correta é escolhida em runtime.

Esse é um dos principais casos de uso para interface dispatch.

------------------------------------------------------------------------

# 16. Custo de Dynamic Dispatch

Dynamic dispatch não deve ser tratado como um erro ou uma característica
indesejável.

É uma ferramenta para polimorfismo runtime.

Entretanto, possui custos.

Uma chamada estática pode ser:

``` text
CALL Dog.speak
```

Uma chamada dinâmica pode ser:

``` text
fn = object.vtable.speak
CALL fn
```

Além da indireção, o principal impacto é que o compilador pode ter menos
informação para:

-   inline;
-   propagar constantes;
-   especializar;
-   remover branches;
-   analisar efeitos entre funções.

Quando possível, otimizações como devirtualization podem transformar uma
chamada dinâmica em estática se o compilador provar o tipo concreto.

------------------------------------------------------------------------

# 17. Relações semânticas finais

A proposta pode ser resumida como:

  Construção                Significado
  ------------------------- ----------------------------------------------------------
  `class B extends A`       `B` herda `A` e é subtipo de `A`
  `B implements X`          `B` declara conformidade com a interface `X`
  `interface Y extends X`   `Y` inclui/refina o contrato `X`
  `extension B { ... }`        adiciona comportamento associado a `B`
  `function`                static dispatch por padrão
  `virtual function`        método elegível para dynamic dispatch
  `override function`       substitui implementação virtual herdada
  `<T: X>`                  constraint genérica com possibilidade de static dispatch

------------------------------------------------------------------------

# 18. Exemplo completo

``` ts
interface Printable {
    function print(read self): void;
}

interface Serializable {
    function serialize(read self): string;
}

interface Entity extends Printable, Serializable {
    function id(read self): u64;
}

class Object {
    virtual function typeName(read self): string {
        return "Object";
    }
}

class User extends Object implements Entity {
    id: u64;
    name: string;

    override function typeName(read self): string {
        return "User";
    }

    function print(read self): void {
        print(self.name);
    }

    function serialize(read self): string {
        // ...
    }

    function id(read self): u64 {
        return self.id;
    }
}

extension User {
    function rename(write self, name: string): void {
        self.name = name;
    }
}
```

As relações são:

``` text
                  Object
                    ^
                    |
                  extends
                    |
                   User
                  /    \
                 /      \
       implements        extension
              /            \
           Entity       comportamento adicional
          /      \
         v        v
 Printable    Serializable
```

------------------------------------------------------------------------

# 19. Modelo de dispatch recomendado

A regra inicial da linguagem deve ser:

``` text
tipo concreto conhecido
        |
        v
STATIC DISPATCH
        |
        +--> direct call
        +--> maior potencial de otimização


tipo concreto desconhecido em runtime
mas contrato/interface conhecido
        |
        v
DYNAMIC DISPATCH
        |
        +--> implementation/vtable lookup
        +--> indirect call
```

O compilador deve preferir static dispatch quando puder provar o destino
concreto.

Dynamic dispatch deve existir quando o programa realmente exige
polimorfismo runtime.

------------------------------------------------------------------------

# 20. Impacto no compilador

A sintaxe de alto nível deve ser resolvida antes do backend.

Pipeline conceitual:

``` text
Source
  |
  v
AST
  |
  +-- class/struct/interface declarations
  +-- extends
  +-- implements
  +-- extension
  +-- virtual/override
  |
  v
Name Resolution / Type Checking
  |
  +-- valida hierarquia
  +-- valida contratos
  +-- valida receiver access
  +-- valida override
  |
  v
HIR
  |
  +-- tipos e símbolos resolvidos
  +-- chamadas associadas resolvidas
  +-- implementação de interface conhecida
  +-- static/dynamic call semanticamente identificável
  |
  v
MIR
  |
  +-- DirectCall
  +-- VirtualCall / InterfaceCall
  +-- ReadAccess / WriteAccess / Move
  |
  v
Storage / ABI lowering
  |
  +-- object layout
  +-- vtables
  +-- interface tables
  +-- representation
  |
  v
C / LLVM Backend
```

O backend não deve decidir se uma relação é `extends`, `implements` ou
`extension`. Essas relações já devem estar semanticamente resolvidas.

------------------------------------------------------------------------

# 21. Invariantes iniciais

1.  `implements` é explícito; compatibilidade estrutural isolada não
    cria conformidade.
2.  `extends` de classes permite no máximo uma classe-base.
3.  Uma classe pode implementar múltiplas interfaces.
4.  Uma interface pode estender múltiplas interfaces.
5.  `extension` não cria subtipagem.
6.  `extension` não cria conformidade com interface.
7.  `override` só é válido para método virtual compatível de uma
    classe-base.
8.  `read`, `write` e `move` fazem parte da assinatura/contrato do
    receiver.
9.  Uma implementação não pode exigir um receiver incompatível com o
    contrato da interface.
10. Métodos não virtuais usam static dispatch por padrão.
11. Dynamic dispatch só é necessário quando o destino concreto não pode
    ser determinado estaticamente ou quando a semântica virtual exige
    seleção runtime.
12. Generic constraints monomorfizadas devem permitir static dispatch
    quando o tipo concreto é conhecido.
13. A representação de vtables/interface tables pertence ao ABI/backend,
    não ao modelo semântico de Access.
14. Otimizações podem devirtualizar chamadas, desde que preservem a
    semântica observável.
15. `read`, `write` e `move` não devem ser alterados pelo mecanismo de
    dispatch.

------------------------------------------------------------------------

# 22. Questões ainda abertas

Este design ainda precisa formalizar:

-   se `class` será sempre reference type;
-   se `struct` será sempre value type;
-   regras de construtores e inicialização da classe-base;
-   classes abstratas;
-   interfaces com implementação padrão;
-   métodos estáticos em interfaces;
-   propriedades/getters/setters em interfaces;
-   covariance/contravariance;
-   regras exatas de override de `read`/`write`/`move`;
-   `final`/`sealed` para classes e métodos;
-   RTTI/type checks;
-   casts entre interfaces/classes;
-   representação exata de interface values;
-   layout de vtables;
-   ABI público de classes/interfaces;
-   downcasting;
-   object safety;
-   interação entre GC/Owned/Region e objetos polimórficos;
-   otimizações de devirtualization;
-   conflito entre extensions importadas de módulos diferentes;
-   resolução de nomes entre método inerente, interface e extension.

------------------------------------------------------------------------

## Direção recomendada

A linguagem mantém conceitos separados e explícitos:

``` text
extends
    "este tipo É um subtipo daquele tipo"

implements
    "este tipo CUMPRE este contrato"

extension
    "adicione este COMPORTAMENTO ao tipo"

virtual / override
    "esta chamada pode depender do tipo concreto em runtime"

<T: Interface>
    "o tipo cumpre o contrato, mas pode continuar conhecido estaticamente"
```

Isso preserva a ergonomia familiar de linguagens como TypeScript sem
herdar automaticamente seu modelo estrutural, ao mesmo tempo em que
oferece uma base adequada para compilação nativa, monomorfização,
controle de memória e otimizações de baixo nível.

---

# 23. Explicit Overload Groups

A linguagem deve suportar overloads explícitos inspirados na abordagem do Odin.

A forma preferida é declarar funções independentes e depois agrupá-las explicitamente sob um mesmo símbolo público:

```ts
function print_user(read value: User): void {
    print_raw(value.name);
}

function print_vec3(read value: Vec3): void {
    print_raw(`(${value.x}, ${value.y}, ${value.z})`);
}

function print_string(read value: string): void {
    print_raw(value);
}

function print = overload {
    print_user,
    print_vec3,
    print_string
};
```

Uso:

```ts
print(user);
print(position);
print("hello");
```

O compilador resolve em compile time:

```text
print(User)
    -> print_user(User)

print(Vec3)
    -> print_vec3(Vec3)

print(string)
    -> print_string(string)
```

Esse mecanismo é **static dispatch**. Não existe vtable, interface lookup ou resolução em runtime.

## 23.1 Preferência por overload explícito

A linguagem deve preferir overloads explicitamente agrupados em vez de transformar automaticamente toda função de mesmo nome em um overload set.

Forma preferida:

```ts
function parse_string(read value: string): Data {
    ...
}

function parse_buffer(read value: Buffer): Data {
    ...
}

function parse = overload {
    parse_string,
    parse_buffer
};
```

Em vez de depender de declarações implícitas como:

```ts
function parse(read value: string): Data {
    ...
}

function parse(read value: Buffer): Data {
    ...
}
```

A forma explícita deixa claro:

- quais funções pertencem ao grupo;
- onde o grupo é criado;
- quais símbolos são expostos sob o mesmo nome;
- quais overloads entram ou não entram em um módulo/import;
- quando uma nova implementação modifica a resolução existente.

A intenção é reduzir resolução implícita e evitar que simplesmente adicionar uma função com o mesmo nome altere silenciosamente o comportamento de código distante.

Regra de design:

```text
same function name
    != overload automaticamente

explicit overload group
    = conjunto de candidatos autorizado
```

## 23.2 `overload` não é `override`

Os conceitos devem permanecer separados.

```text
overload
    -> várias funções candidatas
    -> seleção pela assinatura
    -> compile time
    -> static dispatch

override
    -> substitui comportamento herdado/virtual
    -> participa da hierarquia de classes
    -> pode exigir dynamic dispatch
```

Exemplo de overload:

```ts
function add_i32(a: i32, b: i32): i32 {
    return a + b;
}

function add_f32(a: f32, b: f32): f32 {
    return a + b;
}

function add = overload {
    add_i32,
    add_f32
};
```

Exemplo de override:

```ts
class Animal {
    virtual function speak(read self): void {
        ...
    }
}

class Dog extends Animal {
    override function speak(read self): void {
        ...
    }
}
```

## 23.3 Resolução por shape da assinatura

A resolução do overload considera a assinatura completa da função, e não apenas o nome.

Por exemplo:

```ts
function transform_vec3(read value: Vec3, read matrix: Mat4): Vec3 {
    ...
}

function transform_vec2(read value: Vec2, read matrix: Mat3): Vec2 {
    ...
}

function transform = overload {
    transform_vec3,
    transform_vec2
};
```

Chamadas:

```ts
transform(position3d, matrix4);
transform(position2d, matrix3);
```

O compilador considera:

```text
arity
parameter types
receiver/access requirements
generic constraints
allowed implicit conversions
```

## 23.4 Algoritmo conceitual de resolução

Para uma chamada:

```ts
foo(a, b);
```

E um grupo:

```text
foo
├── foo_a(A, B)
├── foo_b(C, D)
└── foo_generic<T: Interface>(T, T)
```

A resolução deve seguir conceitualmente:

```text
1. localizar o overload group
2. filtrar por aridade
3. verificar compatibilidade de tipos
4. verificar Access requirements
5. resolver parâmetros genéricos
6. validar generic constraints
7. avaliar conversões permitidas
8. ordenar candidatos por especificidade
9. exigir exatamente um melhor candidato
```

Se nenhum candidato for válido:

```text
error: no matching overload for `foo`
```

Se dois ou mais candidatos permanecerem igualmente específicos:

```text
error: ambiguous overload for `foo`
```

O compilador não deve escolher arbitrariamente.

## 23.5 Especificidade

Uma ordem inicial recomendada é:

```text
exact concrete match
    >
constrained generic match
    >
allowed widening/conversion
    >
unconstrained generic fallback
```

Exemplo:

```ts
function show_user(read value: User): void {
    ...
}

function show_display<T: Display>(read value: T): void {
    ...
}

function show_any<T>(read value: T): void {
    ...
}

function show = overload {
    show_user,
    show_display,
    show_any
};
```

Para:

```ts
show(user);
```

onde `User implements Display`, a preferência é:

```text
show_user(User)
    >
show_display<User>(User)
    >
show_any<User>(User)
```

## 23.6 Conversões e ambiguidade

Conversões implícitas devem ter prioridade inferior a exact matches.

Por exemplo:

```ts
function calculate_i64(value: i64): void {
    ...
}

function calculate_f64(value: f64): void {
    ...
}

function calculate = overload {
    calculate_i64,
    calculate_f64
};
```

Se:

```ts
let value: i32 = 10;
calculate(value);
```

E a linguagem permitir tanto:

```text
i32 -> i64
i32 -> f64
```

sem que uma conversão seja mais específica que a outra, o resultado deve ser:

```text
error: ambiguous overload for `calculate`
```

A linguagem deve preferir erro explícito a regras ocultas de desempate.

## 23.7 Integração com `read`, `write` e `move`

Os modos de Access fazem parte da assinatura semântica.

Por exemplo:

```ts
function inspect_user(read value: User): void {
    ...
}

function modify_user(write value: User): void {
    ...
}

function use_user = overload {
    inspect_user,
    modify_user
};
```

O overload resolver deve validar os requisitos de Access antes de considerar uma candidata válida.

Entretanto, Access não deve introduzir seleção mágica baseada apenas em permissividade.

Se um binding com `write` também puder satisfazer uma função `read`, e ambas as candidatas permanecerem igualmente válidas, a linguagem deve possuir uma regra formal de especificidade ou declarar ambiguidade.

A preferência inicial do design é evitar heurísticas implícitas.

```text
Access compatibility
    -> filtra candidatas inválidas

Access permissiveness
    -> não deve silenciosamente escolher uma candidata sem regra formal
```

## 23.8 Generic constraints em overloads

Overload groups podem incluir funções genéricas.

```ts
interface Display {
    function display(read self): string;
}

function print_string(read value: string): void {
    print_raw(value);
}

function print_display<T: Display>(read value: T): void {
    print_raw(value.display());
}

function print = overload {
    print_string,
    print_display
};
```

Então:

```ts
print("hello");
print(user);
print(position);
```

pode resolver para:

```text
string
    -> print_string

User implements Display
    -> print_display<User>

Vec3 implements Display
    -> print_display<Vec3>
```

Com monomorfização, essas chamadas continuam podendo utilizar static dispatch.

## 23.9 Overload groups para métodos associados

O mesmo conceito pode ser usado em `extension`.

```ts
extension Vec3 {
    function scale_f32(write self, factor: f32): void {
        ...
    }

    function scale_vec3(write self, factor: Vec3): void {
        ...
    }

    function scale = overload {
        scale_f32,
        scale_vec3
    };
}
```

Uso:

```ts
position.scale(2.0);
position.scale(Vec3(1.0, 2.0, 1.0));
```

Resolução:

```text
scale(f32)
    -> scale_f32

scale(Vec3)
    -> scale_vec3
```

O mecanismo continua sendo resolvido em compile time.

## 23.10 Representação no compilador

`overload` deve existir principalmente nas camadas de resolução de nomes e type checking.

Source:

```ts
print(user);
```

Symbol table:

```text
print: OverloadGroup
├── Symbol(print_user)
├── Symbol(print_vec3)
└── Symbol(print_string)
```

Após type checking/resolução:

```text
user: User
    -> select Symbol(print_user)
```

O HIR deve preferencialmente conter a chamada concreta:

```text
Call Symbol(print_user), user
```

E o MIR:

```text
DirectCall @print_user(%user)
```

Assim:

```text
Source
    explicit overload group
        |
        v
Name Resolution / Type Checking
        |
        v
selected concrete SymbolId
        |
        v
HIR
    Direct Call
        |
        v
MIR
    DirectCall
```

O MIR e o backend não precisam implementar resolução de overload.

## 23.11 Relação com dispatch

É importante não confundir overload resolution com dynamic dispatch.

```text
EXPLICIT OVERLOAD

print(value)
    |
    +-- compiler conhece os tipos
    |
    +-- resolve uma função em compile time
    |
    +--> DirectCall

runtime lookup: none
```

Enquanto:

```text
INTERFACE / VIRTUAL DISPATCH

value.draw()
    |
    +-- tipo concreto pode ser desconhecido
    |
    +-- implementação selecionada em runtime
    |
    +--> IndirectCall / VirtualCall
```

Portanto:

```text
overload resolution = compile-time polymorphism
virtual/interface dispatch = runtime polymorphism
```

## 23.12 Invariantes de overload

1. Funções com o mesmo nome não formam automaticamente um overload group.
2. A forma preferida é `function name = overload { ... };`.
3. Apenas funções listadas explicitamente pertencem ao grupo.
4. Overload resolution ocorre em compile time.
5. O grupo não deve existir como mecanismo de dispatch em runtime.
6. Aridade faz parte da resolução.
7. Tipos dos parâmetros fazem parte da resolução.
8. Generic constraints fazem parte da resolução.
9. Access requirements fazem parte da validação de candidatas.
10. Conversões implícitas possuem prioridade menor que exact matches.
11. Empates não resolvidos produzem erro de ambiguidade.
12. O compilador nunca escolhe arbitrariamente uma candidata.
13. Após resolução, o HIR deve apontar para um SymbolId concreto sempre que possível.
14. O MIR não precisa conhecer `OverloadGroup` em chamadas já resolvidas.
15. `overload` e `override` são conceitos completamente distintos.

## 23.13 Forma canônica recomendada

A forma canônica e preferida da linguagem é:

```ts
function print_user(read value: User): void {
    ...
}

function print_vec3(read value: Vec3): void {
    ...
}

function print_string(read value: string): void {
    ...
}

function print = overload {
    print_user,
    print_vec3,
    print_string
};
```

Essa sintaxe torna o conjunto de overloads parte explícita da intenção do programador.

Resumo:

```text
function print = overload { ... };

means:
    "crie o símbolo `print` como um conjunto explícito
     destas funções e somente destas funções"
```

Esse modelo é preferível ao overload implícito porque mantém escopo, resolução e evolução da API previsíveis.

