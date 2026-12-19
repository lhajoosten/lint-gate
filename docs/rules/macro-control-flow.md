# Macro control flow

Rule ID `macro-control-flow`. This opt-in C++ rule reports macro replacement lists containing explicit control-flow tokens. Macro expansion can introduce branches and transfers into a callable while the source scanner only sees the invocation. See [C++ Core Guidelines ES.30 and ES.31](https://isocpp.github.io/CppCoreGuidelines/CppCoreGuidelines#res-macros).

```cpp
#define CHOOSE(x) ((x) ? 1 : 0)
```

The report points to the macro name and identifies the first detectable construct in the replacement list. Supported constructs are `if`, `else`, `for`, `while`, `do`, `switch`, `case`, `default`, `catch`, Microsoft `__try` and `__except`, `return`, `co_return`, `break`, `continue`, `goto`, `throw` and the ternary `?` operator. Escaped line continuations are spliced before scanning. Comments, quoted literals, raw strings and numeric literal separators are recognized. Newlines inside block comments and raw strings do not end a replacement list. Standalone logical operators are excluded because raw replacement tokens can also describe declarations or configuration expressions.

```json
{
  "mode": "strict",
  "limits": {},
  "macro_control_flow": true
}
```

The rule is advisory by default. Use `"severities": {"macro-control-flow": "error"}` to block strict and baseline scans. It produces an unscored finding with no baseline waiver. Comparison follows unique macro names within each source file, including across line shifts. Repeated definitions of the same name are ambiguous, including when some of those definitions contain no control flow.

The scanner examines locally visible definitions at their written locations, including conditional-compilation branches. It does not expand macros, resolve external headers, evaluate build configurations or infer token-pasting results. This is a conservative source-level signal, and parser errors still produce incomplete scans.
