# Modified cyclomatic complexity

Rule ID `modified-cyclomatic-complexity`. This opt-in C++ metric uses the same callable boundaries and decision rules as [classic cyclomatic complexity](cyclomatic-complexity.md), with one difference in scoring switch statements. Every `switch` contributes one point, and its `case` and `default` labels contribute none. Decisions inside cases and nested switches still contribute independently.

This supports the switch counting approach proposed by [C++ Core Guidelines F.3](https://isocpp.github.io/CppCoreGuidelines/CppCoreGuidelines#rf-single). A callable with three case labels, one `if` containing `&&`, and one loop scores 7 with the classic rule and 5 with the modified rule. Lizard's classic and modified metrics yield the same scores for that fixture.

```json
{
  "mode": "strict",
  "limits": {},
  "modified_cyclomatic_limits": {"cpp": 10}
}
```

The map accepts positive limits for `cpp`. Equality passes, and omitted limits disable this rule. The classic `limits` map remains independent, so both measures can be enabled in the same policy. Use `modified-cyclomatic-complexity` in `severities` to adjust enforcement. Baseline entries and comparisons use the new rule ID, keeping accepted debt for the two scores independent.
