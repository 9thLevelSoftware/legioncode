import * as PgConnection from "@effect/sql-pg/PgConnection";
import * as Effect from "effect/Effect";
import * as Redacted from "effect/Redacted";

export function createPostgresQuery(binding) {
  return (sql, params) =>
    Effect.runPromise(
      Effect.scoped(
        Effect.flatMap(
          PgConnection.make({
            url: Redacted.make(binding.connectionString),
            prepare: false,
            connectTimeout: "8 seconds",
          }),
          (connection) => connection.query(sql, params, false).pipe(Effect.timeout("8 seconds")),
        ),
      ),
    );
}
