# Conditional expression complexity

Rule ID `conditional-expression-complexity`. This opt-in C++ rule measures the composition of a single condition or conditional expression, following the readability goal of [C++ Core Guidelines ES.40](https://isocpp.github.io/CppCoreGuidelines/CppCoreGuidelines#res-complicated).

The score begins at one. Each logical short-circuit operator (`&&`, `||`, `and`, `or`, including logical folds) and ternary operator (`?:`) in the expression adds one. The scanner selects the condition of an `if`, `while`, `do`, `for` or `switch`, and maximal logical and ternary expressions elsewhere. Nested operators contribute to their containing expression instead of producing duplicate findings. Nested callable bodies are scored independently, and lambda capture initializers belong to the enclosing callable. Parentheses, comments and literals do not add points.

For example, `if ((a && b) || (c ? a : b))` has score four (one initial point and three operators). A chained `a && b && c` has score three. Each finding points to the expression range. This is a source syntax metric covering visible compile-time expressions, including `if constexpr`. Preprocessor conditions and macro expansions are outside scoring.

```json
{
  "mode": "strict",
  "limits": {},
  "conditional_expression_limits": {"cpp": 3}
}
```

Limits must be positive, and equality passes. Configure `conditional-expression-complexity` in `severities` to adjust enforcement independently of the callable complexity rules. The identity includes the normalized expression tokens and its enclosing scopes, so line shifts and whitespace changes retain the same identity. A changed expression is a new observation, and repeated identical expressions in the same scope are ambiguous for baseline waivers and comparisons.
