# Boolean parameter count

Rule ID `boolean-parameter-count`. This opt-in C++ rule reports callable definitions with more explicitly declared boolean value parameters than the configured limit. Multiple positional flags can make call sites hard to understand. The [C++ Best Practices guidance on maintainability](https://github.com/cpp-best-practices/cppbestpractices/blob/master/05-Considering_Maintainability.md#consider-avoiding-boolean-parameters) discusses this problem. Some APIs legitimately require boolean arguments. Consider whether a named option, enum or separate operation would communicate intent more clearly.

The score counts top-level parameters whose type is explicitly spelled `bool` and passed by scalar value, including unnamed, defaulted and cv-qualified values. Pointers, references, arrays, function pointer parameters, type aliases and template-dependent types are excluded. Captures and template parameters are excluded. Nested lambdas and local-class methods are independent callables. Declarations without bodies are skipped. The scanner uses source syntax without type resolution or macro expansion. A parenthesized name such as `bool (flag)` can be syntactically ambiguous with an unnamed function parameter. If the parser classifies it as a function declarator, it is excluded.

```json
{
  "mode": "strict",
  "limits": {},
  "boolean_parameter_limits": {"cpp": 1}
}
```

Limits must be positive, and equality passes. The rule reports warnings by default. To enforce the limit in strict or baseline mode, set `"boolean-parameter-count": "error"` in `severities`. The total parameter count rule remains independently configurable. Findings use the callable range and the usual C++ signature identity, so line shifts preserve existing baseline matches while signature changes may introduce a new finding.
