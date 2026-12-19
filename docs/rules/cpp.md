# C++ source checks

Use `cpp` in `limits`, `modified_cyclomatic_limits`, `conditional_expression_limits`, `nesting_limits`, `parameter_limits`, `boolean_parameter_limits` or `callable_line_limits` to enable the corresponding rule for C++. The [mixed-language example policy](../../examples/mixed-language-policy.json) enables the first three checks with strict enforcement. C++ is opt-in. The default policy continues to scan Rust, TypeScript, TSX and Python.

The scanner recognizes `.cpp`, `.cc`, `.cxx`, `.C`, `.hpp`, `.hh`, `.hxx` and `.h`. When a C++ rule is active, selected `.h` files are parsed as C++ because the extension is shared by C and C++. Use policy exclusions to omit C-only headers or headers that require unsupported syntax. Extension matching is case-sensitive. `.c` and other unsupported extensions are skipped under the same file selection rules as other languages.

Enable `macro_control_flow` to report explicit control flow hidden in local macro definitions. See [macro control flow](macro-control-flow.md).

## Rule coverage

| Rule | C++ behavior |
| --- | --- |
| `cyclomatic-complexity` | Starts at one for every callable. Adds one for each `if` (including `else if` and `if constexpr`), traditional or range-based `for`, `while`, `do`, non-default `case`, `catch`, Microsoft `__except`, ternary and short-circuit `&&`, `\|\|`, `and` or `or`. A logical fold expression contributes one point. |
| `modified-cyclomatic-complexity` | Counts each switch as one decision and ignores its case labels. See the [modified rule](modified-cyclomatic-complexity.md). |
| `conditional-expression-complexity` | Scores individual conditional expressions. See the [conditional expression rule](conditional-expression-complexity.md). |
| `macro-control-flow` | Reports source-defined macros containing explicit branches, loops, transfers or ternary operators. |
| `nesting-depth` | Maximum number of enclosing control-flow constructs inside the body. `if`, loops, switch, try (including Microsoft `__try`) and ternaries add levels. A flat `else if` chain shares one level. |
| `parameter-count` | Counts declared top-level parameters. Defaulted parameters, unnamed typed parameters, function pointers and template parameter packs each count once. Captures, template parameters, a lone `void` and a bare variadic `...` do not count. |
| `boolean-parameter-count` | Counts explicitly spelled scalar `bool` parameters, including unnamed and defaulted values. See the [boolean parameter rule](boolean-parameter-count.md). |
| `callable-lines` | Counts physical code lines inside the callable's body using the [shared rule](callable-lines.md). |

Function and method definitions, constructors, destructors, conversion and other overloaded operators, function templates and lambdas are callable boundaries. Declarations and defaulted or deleted members have no executable body and are excluded. Nested lambdas and local-class methods own their own bodies. Lambda capture initializers are evaluated when the lambda is created and contribute to the surrounding callable’s complexity, nesting depth and body line count. Cyclomatic scoring includes decisions in constructor initializer lists. Nesting and callable lines are measured from the body, including function-try-blocks. C++ cognitive complexity, duplication, empty-handler and finally-exit checks are unavailable.

The scored rules use the existing per-language positive limits, source locations, severity overrides, strict and baseline modes, and candidate-to-base comparison. Equality with a limit passes. Macro control flow is unscored and uses configurable severity without baseline waivers.

## Identity and preprocessing

Named C++ routines use a syntactic signature in the last scope component. Declarator tokens, including qualified names, parameter declarations and member qualifiers, distinguish overloads. Function template headers are included. Namespace and class scopes qualify inline definitions, and reopened namespaces share a scope. Spacing, comments and unrelated line shifts do not change a declaration's signature. Parameter renames or other signature changes may yield a new identity. No C++ type resolution is performed, so aliases and semantically equivalent signature spellings are not unified. Repeated identities remain ambiguous and cannot inherit baseline waivers. A bound lambda uses its binding name, and unbound anonymous callables cannot inherit a waiver.

The grammar parses raw source without running a compiler, resolving includes, evaluating preprocessor conditions or expanding macros. All syntactically visible branches of `#if`/`#else` are analyzed. Preprocessor expressions themselves add no complexity. If the branches contain definitions with the same identity, each is scored and the identity is ambiguous for comparisons and waivers.

Windows calling convention keywords such as `__stdcall`, `__cdecl`, `__fastcall` and `__vectorcall` are supported on free functions and member declarations and definitions. The scanner can retry member syntax rejected by the pinned grammar by ignoring misplaced explicit calling convention keywords at their original byte offsets. The recovery is limited to declaration syntax errors involving these reserved modifiers. Project-specific macros and aliases such as `WINAPI` that must be expanded to form valid declaration syntax can produce a parse diagnostic. A selected file with a parser error produces a diagnostic with the path and range and makes the gate exit with code 2. Macro-generated or build-configuration-dependent code may require a separate compiler-based analysis.
