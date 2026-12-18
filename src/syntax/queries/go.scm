; After the grammar's own query, which puts its generic identifier patterns last:
; for a node two patterns match, the last wins.

(call_expression
  function: (identifier) @function)
(call_expression
  function: (identifier) @function.builtin
  (#match? @function.builtin "^(append|cap|clear|close|complex|copy|delete|imag|len|make|max|min|new|panic|print|println|real|recover)$"))
(call_expression
  function: (selector_expression
    field: (field_identifier) @function.method))

(function_declaration
  name: (identifier) @function)
(method_declaration
  name: (field_identifier) @function.method)

(parameter_declaration
  name: (identifier) @variable.parameter)
(variadic_parameter_declaration
  name: (identifier) @variable.parameter)
