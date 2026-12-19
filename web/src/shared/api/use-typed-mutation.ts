import type { GraphQLTaggedNode, MutationParameters } from "relay-runtime";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { commitMutation, useRelayEnvironment } from "react-relay";

import { ApiError } from "./errors";

export function useTypedGraphqlMutation<TOperation extends MutationParameters, TResult>(
  operation: GraphQLTaggedNode,
  readResult: (response: TOperation["response"]) => TResult,
) {
  const relayEnvironment = useRelayEnvironment();
  const readResultRef = useRef(readResult);
  useEffect(() => {
    readResultRef.current = readResult;
  }, [readResult]);
  const inFlightRef = useRef(0);
  const [inFlightCount, setInFlightCount] = useState(0);
  const mutate = useCallback(
    (variables: TOperation["variables"]) =>
      new Promise<TResult>((resolve, reject) => {
        inFlightRef.current += 1;
        setInFlightCount(inFlightRef.current);
        let finished = false;
        const finish = () => {
          if (finished) return;
          finished = true;
          inFlightRef.current -= 1;
          setInFlightCount(inFlightRef.current);
        };
        try {
          commitMutation<TOperation>(relayEnvironment, {
            mutation: operation,
            variables,
            onCompleted: (response, errors) => {
              finish();
              if (errors?.length) {
                reject(new ApiError(errors[0]?.message ?? "GraphQLエラーが発生しました"));
                return;
              }
              try {
                resolve(readResultRef.current(response));
              } catch (reason) {
                reject(reason);
              }
            },
            onError: (reason) => {
              finish();
              reject(reason);
            },
          });
        } catch (reason) {
          finish();
          reject(reason);
        }
      }),
    [operation, relayEnvironment],
  );
  // 呼び出し側が依存配列に使えるよう、戻り値のオブジェクトも安定させる
  return useMemo(() => ({ mutate, isInFlight: inFlightCount > 0 }), [mutate, inFlightCount]);
}
