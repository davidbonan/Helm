; After the grammar's own query: for a node two patterns match, the last wins.

(call
  function: (attribute attribute: (identifier) @function.method))

(class_definition
  name: (identifier) @type)

(parameters (identifier) @variable.parameter)
(typed_parameter (identifier) @variable.parameter)
(default_parameter name: (identifier) @variable.parameter)
(typed_default_parameter name: (identifier) @variable.parameter)
(lambda_parameters (identifier) @variable.parameter)

((identifier) @variable.builtin
 (#match? @variable.builtin "^(self|cls)$"))
