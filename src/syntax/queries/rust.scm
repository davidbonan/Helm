; After the grammar's own query: for a node two patterns match, the last wins.

[(integer_literal) (float_literal)] @number

((use_list (identifier) @type)
 (#match? @type "^[A-Z]"))
((scoped_identifier name: (identifier) @type)
 (#match? @type "^[A-Z]"))
((use_as_clause alias: (identifier) @type)
 (#match? @type "^[A-Z]"))

(lifetime "'" @label (identifier) @label)

(shorthand_field_initializer (identifier) @variable)

(closure_parameters (identifier) @variable.parameter)

(macro_definition name: (identifier) @function.macro)

[
  "?" "=" "==" "!=" "<=" ">=" "+" "-" "%"
  "+=" "-=" "*=" "/=" "%=" "&=" "|=" "^=" "<<=" ">>="
  "&&" "||" "=>" "->" ".." "..=" "^" "<<" ">>"
] @operator

(binary_expression "/" @operator)
(binary_expression "|" @operator)
(binary_expression "<" @operator)
(binary_expression ">" @operator)
(unary_expression "!" @operator)

((identifier) @constant
 (#match? @constant "^[A-Z][A-Z\\d_]+$"))
