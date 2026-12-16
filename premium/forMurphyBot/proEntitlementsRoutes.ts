import type { FastifyInstance } from "fastify";
import { z } from "zod";
import { PremiumEntitlementModel } from "../../database/schemas/PremiumEntitlement";
import { env } from "../../env";
import { safeSecretEqual } from "../../utils/safeSecrets";

/* Answers the request that src/services/premium/remoteEntitlements.ts already sends (Murphy Pro) and that the
   Murphy Chat premium bridge sends too. apiBootstrapService.ts already lets this path through without a session,
   so the shared PRO_SERVICE_API_KEY is the only protection: the route doesn't exist while the key is unset. */

const bodySchema = z.object({
	scope: z.enum(["user", "guild"]),
	ids: z.array(z.string().regex(/^\d{17,20}$/)).min(1).max(200),
});

export function registerProEntitlementsRoutes(fastify: FastifyInstance) {
	const key = env.PRO_SERVICE_API_KEY;
	if (!key || key.length < 32) return;

	fastify.post(
		"/api/internal/pro/entitlements",
		{ config: { rateLimit: { max: 600, timeWindow: "1 minute" } } },
		async (request, reply) => {
			const header = request.headers.authorization ?? "";
			if (!header.startsWith("Bearer ") || !safeSecretEqual(header.slice(7), key))
				return reply.status(401).send({ error: "Unauthorized" });

			const parsed = bodySchema.safeParse(request.body);
			if (!parsed.success) return reply.status(400).send({ error: "Invalid request" });
			const { scope, ids } = parsed.data;

			const rows = await PremiumEntitlementModel.find({
				active: true,
				...(scope === "user"
					? { discordUserId: { $in: ids } }
					: { "claims.guildId": { $in: ids } }),
			})
				.limit(10_000)
				.lean()
				.maxTimeMS(1_200);

			return reply.header("cache-control", "no-store").send({
				entries: rows.map((row) => ({
					_id: String(row._id),
					platform: row.platform,
					platformUserId: row.platformUserId,
					discordUserId: row.discordUserId,
					source: row.source ?? null,
					planId: row.planId ?? null,
					plan: row.plan ?? null,
					scope: row.scope ?? null,
					tierName: row.tierName ?? null,
					active: row.active,
					billingSuspended: Boolean(row.billingSuspended),
					expiresAt: row.expiresAt ? new Date(row.expiresAt).toISOString() : null,
					maxQuota: row.maxQuota,
					amountCents: row.amountCents,
					claims: row.claims.map((claim: { guildId: string; claimedAt: Date }) => ({
						guildId: claim.guildId,
						claimedAt: new Date(claim.claimedAt).toISOString(),
					})),
				})),
			});
		},
	);
}
