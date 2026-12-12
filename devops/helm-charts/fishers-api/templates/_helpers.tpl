{{- define "fishers-api.name" -}}fishers-api{{- end -}}

{{- define "fishers-api.labels" -}}
app.kubernetes.io/name: fishers-api
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/component: api
app.kubernetes.io/part-of: fishers
app.kubernetes.io/managed-by: {{ .Release.Service }}
fishers.cloud/env: {{ .Values.env | quote }}
{{- end -}}

{{- define "fishers-api.selectorLabels" -}}
app.kubernetes.io/name: fishers-api
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "fishers-api.hostname" -}}
{{- if not .Values.hostname }}{{- fail "hostname is empty. Set it in values-<env>.yaml — it becomes PUBLIC_WEB_BASE, which is baked into every share link the API mints." }}{{- end }}
{{- .Values.hostname }}
{{- end -}}

{{- /* The Secret the Zalando operator writes the owner's credentials into. */ -}}
{{- define "fishers-api.dbSecret" -}}
{{ .Values.db.owner }}.{{ .Values.db.clusterName }}.credentials.postgresql.acid.zalan.do
{{- end -}}

{{- /*
  Vault, for per-club Stripe keys. Only called when vault.enabled.
  brand comes from the brand overlay (tools/brand `helm`), env from values-<env>.yaml.
*/ -}}
{{- define "fishers-api.vaultKvPrefix" -}}
{{- if .Values.vault.kvPrefix }}
{{- .Values.vault.kvPrefix }}
{{- else }}
{{- if not (and .Values.brand .Values.env) }}{{- fail "vault.enabled needs `brand` and `env` (the brand overlay sets brand), or vault.kvPrefix and vault.role set explicitly." }}{{- end }}
{{- printf "%s/%s" .Values.brand .Values.env }}
{{- end }}
{{- end -}}

{{- define "fishers-api.vaultRole" -}}
{{- if .Values.vault.role }}
{{- .Values.vault.role }}
{{- else }}
{{- if not (and .Values.brand .Values.env) }}{{- fail "vault.enabled needs `brand` and `env` (the brand overlay sets brand), or vault.role set explicitly." }}{{- end }}
{{- printf "%s-%s-api" .Values.brand .Values.env }}
{{- end }}
{{- end -}}
