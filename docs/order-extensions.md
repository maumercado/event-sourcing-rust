# Order Extensions

Every order shares the same core fields. Each customer can add their own on
top, and change them while the order is still editable.

## Where the work happens

| Side | What it does | Can it fail? |
|------|--------------|--------------|
| Command | Reads the customer's config, checks the payload, builds the fields | Yes |
| Event | `OrderExtended` stores the checked fields and the config version | No |
| Apply | Merges the stored fields into the order | No |

`apply` never reads the configuration. A customer can change their rules
tomorrow and old orders still rebuild exactly as they were.

## Configuration

Rules are stored per customer as `ExtensionConfigured` events, so the config has
history and a version. There are two rule sets: `on_create` and `on_update`.

```bash
curl -X PUT localhost:3000/customers/$CUSTOMER_ID/extension-config \
  -H 'content-type: application/json' -d '{
  "on_create": [
    { "name": "po_number", "type": "string", "required": true,
      "source": { "payload": "po" } }
  ],
  "on_update": [
    { "name": "shipping", "type": "object", "source": { "payload": "shipping" },
      "fields": [
        { "name": "carrier", "type": "string", "source": { "payload": "carrier" } },
        { "name": "instructions", "type": "string", "source": { "payload": "instructions" } }
      ] }
  ]
}'
```

A `source` is either `{ "payload": "key" }` or `{ "literal": value }`. Types are
`string`, `number`, `bool` and `object`.

## Creating and modifying

```bash
# Create: values for on_create go in "extension"
curl -X POST localhost:3000/orders -H 'content-type: application/json' \
  -d '{ "customer_id": "'$CUSTOMER_ID'", "items": [], "extension": { "po": "PO-7781" } }'

# Modify: the body is checked against on_update
curl -X PATCH localhost:3000/orders/$ORDER_ID/extension \
  -H 'content-type: application/json' -d '{ "shipping": { "carrier": "DHL" } }'
```

## Rules

- A rejected payload records nothing. On create, no order is left behind.
- Values that no rule reads are rejected, not dropped.
- Objects merge key by key. Other values are replaced.
- A change that alters nothing records no event.
- Orders are frozen once submitted. Changes return `409 Conflict`.
- Two writers racing on one order: one gets `409 Conflict` and retries.

## Not covered

- Arrays, dates and enums.
- Removing a field once set.
- Custom logic per customer (a trait or a sandbox would be the next step).
- Caching: the config is replayed on each create and modify.
- Authentication: like the rest of this demo API, the config endpoint is open.
