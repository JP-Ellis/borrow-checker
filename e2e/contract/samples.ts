// Generated from `crates/bc-api` by `mise run gen:api`. Do not edit.

import type {
  AccountPatchDto,
  AmendTransactionArgs,
  AmortizationSchedule,
  ApplyReport,
  BalanceCheckStatusInfo,
  BatchState,
  BcError,
  BudgetPatch,
  BudgetStatusRow,
  BudgetTreeNode,
  CategoryReport,
  CategoryReportArgs,
  ClosePreviewDto,
  CommitResult,
  CommodityInfo,
  CommodityPatch,
  Cost,
  CreateReportDefinitionArgs,
  CreatedAccounts,
  CreatedToken,
  DeclarationKindInfo,
  DepreciationPolicyDto,
  DevicePoll,
  DiscardPreview,
  EffectiveDate,
  ExportLedgerArgs,
  ExportedLedger,
  ImportBlocker,
  ImportProfileInfo,
  LegFateInfo,
  MetaKeyDefDto,
  MetaValueDto,
  MetadataKeyUsage,
  NetWorth,
  NewToken,
  NoArgs,
  Period,
  PluginInfo,
  PostingAmount,
  PreviewResult,
  PreviewUploadArgs,
  ProfileDetail,
  RecordTransactionArgs,
  RecordValuationArgs,
  RejectedRow,
  Reply,
  ReportDefinitionDetail,
  ReportDefinitionInfo,
  ReportDocument,
  ReportInfo,
  ReportNameArgs,
  RowFateInfo,
  RunReportArgs,
  SetLoanTermsArgs,
  SourceStatusInfo,
  SyncReport,
  TokenInfo,
  UpdateImportProfileArgs,
  UpdateReportDefinitionArgs,
} from '../../web/src/lib/api/generated/contract.js';
import type { Wire } from './wire.js';

({}) satisfies Wire<NoArgs>;
({}) satisfies Wire<AccountPatchDto>;
({
  "parent_id": null,
  "description": null,
  "opened_on": null
}) satisfies Wire<AccountPatchDto>;
({
  "name": "Cash",
  "parent_id": "account_1",
  "opened_on": "2026-01-31",
  "closed_on": "2026-01-31",
  "acquisition": {
    "date": null,
    "cost": {
      "value": "10.50",
      "currency_code": "AUD"
    },
    "depreciation_policy": {
      "type": "straight_line",
      "annual_rate": "0.25"
    }
  }
}) satisfies Wire<AccountPatchDto>;
({
  "type": "none"
}) satisfies Wire<DepreciationPolicyDto>;
({
  "cascade": [
    {
      "id": "account_1",
      "name": "Assets:Cash"
    }
  ],
  "balances": [
    [
      {
        "id": "account_1",
        "name": "Assets:Cash"
      },
      [
        {
          "value": "10.50",
          "currency_code": "AUD"
        }
      ]
    ]
  ],
  "postings_after": 1
}) satisfies Wire<ClosePreviewDto>;
({
  "account": {
    "id": "account_2",
    "name": "Car",
    "path": "Assets :: Car",
    "parent_id": "account_1",
    "account_type": "Asset",
    "description": null,
    "commodity_codes": [
      "AUD"
    ],
    "tags": [],
    "opened_on": "2026-01-31",
    "closed_on": null,
    "archived": false,
    "acquisition": null,
    "event_count": 1
  },
  "created": true,
  "also_created": [
    {
      "id": "account_1",
      "name": "Assets"
    }
  ]
}) satisfies Wire<CreatedAccounts>;
({
  "account": "Assets:Car",
  "counterpart": "Equity:Revaluation",
  "value": {
    "value": "10.50",
    "currency_code": "AUD"
  },
  "source": "manual_estimate",
  "date": "2026-01-31"
}) satisfies Wire<RecordValuationArgs>;
({
  "account": "Assets:Loan",
  "principal": {
    "value": "10.50",
    "currency_code": "AUD"
  },
  "annual_rate": "0.065",
  "start_date": "2026-01-31",
  "term_months": 12,
  "repayment_frequency": {
    "type": "monthly"
  },
  "compounding_frequency": "daily",
  "offset_accounts": [
    "Assets:Offset"
  ]
}) satisfies Wire<SetLoanTermsArgs>;
({
  "commodity": "AUD",
  "rows": [
    {
      "payment_number": 1,
      "date": "2026-01-31",
      "total_payment": "10.50",
      "principal": "10.00",
      "interest": "0.50",
      "remaining_balance": "0"
    }
  ]
}) satisfies Wire<AmortizationSchedule>;
({
  "Stored": {
    "value": "10.50",
    "currency_code": "AUD"
  }
}) satisfies Wire<PostingAmount>;
({
  "Derived": [
    {
      "value": "10.50",
      "currency_code": "AUD"
    }
  ]
}) satisfies Wire<PostingAmount>;
("Ambiguous") satisfies Wire<PostingAmount>;
({
  "basis": {
    "per_unit": {
      "value": "10.50",
      "currency_code": "AUD"
    }
  },
  "date": "2026-01-31",
  "label": null
}) satisfies Wire<Cost>;
({
  "text": "invoice"
}) satisfies Wire<MetaValueDto>;
({
  "number": "1.5"
}) satisfies Wire<MetaValueDto>;
({
  "boolean": true
}) satisfies Wire<MetaValueDto>;
({
  "date": "2026-01-31"
}) satisfies Wire<MetaValueDto>;
({
  "timestamp": "1970-01-01T00:00:00Z"
}) satisfies Wire<MetaValueDto>;
({
  "amount": {
    "value": "10.50",
    "currency_code": "AUD"
  }
}) satisfies Wire<MetaValueDto>;
({
  "date": "2026-01-31",
  "description": "Supermarket",
  "metadata": [
    {
      "key": "payee",
      "value": "Supermarket"
    }
  ],
  "tags": [
    "trip:example"
  ],
  "postings": [
    {
      "account": "Expenses:Food",
      "amount": {
        "value": "10.50",
        "currency_code": "AUD"
      },
      "price": null,
      "cost": null,
      "spread": {
        "from": "2026-01-31",
        "until": "2026-01-31"
      },
      "metadata": [],
      "tags": []
    },
    {
      "account": "Assets:Cash",
      "amount": null,
      "price": null,
      "cost": null,
      "spread": null,
      "metadata": [],
      "tags": []
    }
  ]
}) satisfies Wire<RecordTransactionArgs>;
({
  "target": {
    "kind": "id",
    "id": "transaction_1"
  },
  "changes": {},
  "postings": [
    {
      "kind": "set",
      "posting": {
        "kind": "named",
        "name": "Expenses:Food"
      },
      "changes": {}
    },
    {
      "kind": "remove",
      "posting": {
        "kind": "named",
        "name": "Expenses:Food"
      }
    }
  ]
}) satisfies Wire<AmendTransactionArgs>;
({
  "target": {
    "kind": "find",
    "account": "Assets:Cash",
    "date": "2026-01-31"
  },
  "changes": {
    "date": "2026-01-31",
    "description": "Supermarket",
    "set_metadata": [
      {
        "key": "payee",
        "value": "Supermarket"
      }
    ],
    "clear_metadata": [
      "note"
    ],
    "add_tags": [
      "trip:example"
    ],
    "remove_tags": [
      "trip:other"
    ]
  },
  "postings": [
    {
      "kind": "set",
      "posting": {
        "kind": "account_amount",
        "account": "Expenses:Food",
        "amount": {
          "value": "10.50",
          "currency_code": "AUD"
        }
      },
      "changes": {
        "price": null,
        "cost": null,
        "spread": null
      }
    }
  ]
}) satisfies Wire<AmendTransactionArgs>;
({
  "target": {
    "kind": "find",
    "account": "Assets:Cash",
    "date": "2026-01-31",
    "amount": "10.50"
  },
  "changes": {},
  "postings": [
    {
      "kind": "add",
      "posting": {
        "account": "Assets:Cash",
        "amount": null,
        "price": null,
        "cost": null,
        "spread": null,
        "metadata": [],
        "tags": []
      }
    },
    {
      "kind": "set",
      "posting": {
        "kind": "named",
        "name": "Expenses:Food"
      },
      "changes": {
        "account": "Expenses:Household",
        "amount": {
          "value": "10.50",
          "currency_code": "AUD"
        },
        "price": {
          "per_unit": {
            "value": "10.50",
            "currency_code": "AUD"
          }
        },
        "cost": {
          "total": {
            "value": "10.50",
            "currency_code": "AUD"
          }
        },
        "lot_date": "2026-01-31",
        "lot_label": "lot-a",
        "spread": {
          "from": "2026-01-31",
          "until": "2026-01-31"
        }
      }
    }
  ]
}) satisfies Wire<AmendTransactionArgs>;
({
  "kind": "leg",
  "transaction_id": "transaction_1",
  "leg": {
    "reference": "source_ref_1",
    "account": "Assets:Cash",
    "date": "2026-01-31",
    "narration": "Supermarket",
    "amount": {
      "value": "10.50",
      "currency_code": "AUD"
    }
  }
}) satisfies Wire<RejectedRow>;
({
  "kind": "transaction",
  "deleted_transaction_id": "transaction_2",
  "legs": [
    {
      "reference": "source_ref_1",
      "account": "Assets:Cash",
      "date": "2026-01-31",
      "narration": "Supermarket",
      "amount": {
        "value": "10.50",
        "currency_code": "AUD"
      }
    }
  ]
}) satisfies Wire<RejectedRow>;
({
  "id": "commodity_1",
  "code": "ACME",
  "symbol": null,
  "aliases": [],
  "decimals": 2,
  "is_iso": false,
  "symbol_after": false,
  "name": null,
  "exchange": null,
  "description": null,
  "active_from": null,
  "active_until": null
}) satisfies Wire<CommodityInfo>;
({
  "id": "commodity_1",
  "code": "ACME",
  "symbol": null,
  "aliases": [],
  "decimals": 2,
  "is_iso": false,
  "symbol_after": false,
  "name": null,
  "exchange": null,
  "description": null,
  "active_from": "2026-01-31",
  "active_until": "2026-01-31"
}) satisfies Wire<CommodityInfo>;
({}) satisfies Wire<CommodityPatch>;
({
  "name": null,
  "symbol": null,
  "exchange": null,
  "description": null,
  "active_from": null,
  "active_until": null
}) satisfies Wire<CommodityPatch>;
({
  "name": "Acme Ltd",
  "add_aliases": [
    "acme-shares"
  ],
  "remove_aliases": [
    "acme"
  ],
  "decimals": 4,
  "is_iso": false,
  "active_from": "2026-01-31"
}) satisfies Wire<CommodityPatch>;
({
  "key": "invoice",
  "ty": "number",
  "created_at": null
}) satisfies Wire<MetaKeyDefDto>;
({
  "key": "invoice",
  "ty": "number",
  "created_at": "1970-01-01T00:00:00Z"
}) satisfies Wire<MetaKeyDefDto>;
({
  "key": "invoice",
  "ty": "number",
  "created_at": "1970-01-01T00:00:00Z",
  "usage": {
    "transactions": 2,
    "postings": 1
  },
  "mismatched": 1
}) satisfies Wire<MetadataKeyUsage>;
({
  "name": "csv",
  "kind": "importer",
  "sdk_abi": 0,
  "file_name": "csv.wasm",
  "source_path": "/plugins/csv.wasm",
  "is_deprecated": false
}) satisfies Wire<PluginInfo>;
({
  "type": "monthly"
}) satisfies Wire<Period>;
({
  "type": "fortnightly",
  "anchor": "2026-01-31"
}) satisfies Wire<Period>;
({
  "type": "financial_year",
  "start_month": 7,
  "start_day": 1
}) satisfies Wire<Period>;
({
  "type": "custom",
  "days": 10,
  "weeks": null,
  "months": null
}) satisfies Wire<Period>;
("2026-01-31") satisfies Wire<EffectiveDate>;
({}) satisfies Wire<BudgetPatch>;
({
  "name": null,
  "target": null
}) satisfies Wire<BudgetPatch>;
({
  "target": {
    "text": "(30.00 / 4)",
    "currency_code": "AUD"
  },
  "intent": "goal"
}) satisfies Wire<BudgetPatch>;
({
  "budget": {
    "id": "budget_1",
    "account": {
      "id": "account_1",
      "name": "Expenses :: Groceries"
    },
    "governing": null
  },
  "window_start": "2026-01-31",
  "window_end": "2026-01-31",
  "commodity": null,
  "allocated": "0",
  "actuals": "0",
  "rollover": "0",
  "available": "0",
  "mixed": false,
  "unvalued": [
    {
      "value": "10.50",
      "currency_code": "AUD"
    }
  ]
}) satisfies Wire<BudgetStatusRow>;
({
  "id": "budget_1",
  "kind": "budget",
  "account_id": "account_1",
  "label": "Groceries",
  "tag_filter": null,
  "actual": [
    {
      "value": "10.50",
      "currency_code": "AUD"
    }
  ],
  "target": null,
  "target_expr": null,
  "intent": null,
  "default_intent": "limit",
  "claimed": "0.5",
  "unallocated": "0",
  "unbudgeted": "0",
  "verdict": null,
  "worst_descendant": null,
  "mixed": false,
  "double_counted": false,
  "over_allocated": false,
  "sign_flip": false,
  "native_period_label": "monthly",
  "has_mixed_period": false,
  "children": [],
  "unvalued": []
}) satisfies Wire<BudgetTreeNode>;
({
  "total": {
    "value": "10.50",
    "currency_code": "AUD"
  },
  "holdings": [
    {
      "account": {
        "id": "account_1",
        "name": "Assets :: Cash"
      },
      "archived": false,
      "balance": {
        "value": "10.50",
        "currency_code": "AUD"
      },
      "valuation": {
        "kind": "native"
      }
    },
    {
      "account": {
        "id": "account_1",
        "name": "Assets :: Cash"
      },
      "archived": true,
      "balance": {
        "value": "10.50",
        "currency_code": "AUD"
      },
      "valuation": {
        "kind": "converted",
        "amount": {
          "value": "10.50",
          "currency_code": "AUD"
        }
      }
    },
    {
      "account": {
        "id": "account_1",
        "name": "Assets :: Cash"
      },
      "archived": false,
      "balance": {
        "value": "10.50",
        "currency_code": "AUD"
      },
      "valuation": {
        "kind": "unvalued"
      }
    }
  ],
  "converted": [
    {
      "value": "10.50",
      "currency_code": "AUD"
    }
  ],
  "unvalued": [
    {
      "value": "10.50",
      "currency_code": "AUD"
    }
  ]
}) satisfies Wire<NetWorth>;
({
  "start": "2026-01-31",
  "end": "2026-01-31",
  "accounts": [
    "Expenses:Groceries"
  ],
  "tags": [
    "trip"
  ],
  "commodity": null
}) satisfies Wire<CategoryReportArgs>;
({
  "start": "2026-01-31",
  "end": "2026-01-31",
  "rows": [
    {
      "account": {
        "id": "account_1",
        "name": "Assets :: Cash"
      },
      "depth": 0,
      "own": {
        "value": "10.50",
        "currency_code": "AUD"
      },
      "rolled_up": {
        "value": "10.50",
        "currency_code": "AUD"
      }
    }
  ],
  "total": {
    "value": "10.50",
    "currency_code": "AUD"
  },
  "excluded_postings": 1,
  "ambiguous_transactions": 0
}) satisfies Wire<CategoryReport>;
({
  "id": "report_definition_1",
  "name": "card-split",
  "reporter": "card-split",
  "installed": true,
  "created_at": "1970-01-01T00:00:00Z"
}) satisfies Wire<ReportDefinitionInfo>;
({
  "id": "report_definition_1",
  "name": "card-split",
  "reporter": "card-split",
  "config": {
    "card": "Liabilities:Card"
  },
  "created_at": "1970-01-01T00:00:00Z"
}) satisfies Wire<ReportDefinitionDetail>;
({
  "name": "card-split"
}) satisfies Wire<ReportNameArgs>;
({
  "name": "card-split",
  "reporter": "card-split",
  "config": {
    "card": "Liabilities:Card"
  }
}) satisfies Wire<CreateReportDefinitionArgs>;
({
  "name": "card-split",
  "new_name": null,
  "reporter": "card-split",
  "config": null
}) satisfies Wire<UpdateReportDefinitionArgs>;
({
  "name": "card-split",
  "params": [
    {
      "key": "owner",
      "value": {
        "text": "July"
      }
    },
    {
      "key": "owner",
      "value": {
        "date": "2026-01-31"
      }
    },
    {
      "key": "owner",
      "value": {
        "range": {
          "from": "2026-01-31",
          "until": "2026-01-31"
        }
      }
    },
    {
      "key": "owner",
      "value": {
        "account": "Liabilities:Card"
      }
    },
    {
      "key": "owner",
      "value": {
        "tag": "trip:example"
      }
    },
    {
      "key": "owner",
      "value": {
        "boolean": true
      }
    },
    {
      "key": "owner",
      "value": {
        "choice": "alex"
      }
    }
  ]
}) satisfies Wire<RunReportArgs>;
({
  "title": "Card split",
  "description": "Who owes what on the card.",
  "params": [
    {
      "key": "owner",
      "label": "Owner",
      "required": true,
      "kind": {
        "choice": [
          {
            "value": "alex",
            "label": "Alex"
          }
        ]
      },
      "default": {
        "choice": "alex"
      }
    },
    {
      "key": "period",
      "label": "Period",
      "required": false,
      "kind": "range",
      "default": null
    }
  ]
}) satisfies Wire<ReportInfo>;
({
  "title": "Card split",
  "subtitle": null,
  "sections": [
    {
      "title": null,
      "collapsed": false,
      "blocks": [
        {
          "stats": [
            {
              "label": "Owed",
              "value": {
                "amount": {
                  "value": "10.50",
                  "currency_code": "AUD"
                }
              },
              "tone": "warn"
            }
          ]
        },
        {
          "table": {
            "title": null,
            "columns": [
              {
                "label": "Value",
                "align": "end"
              },
              {
                "label": "Value",
                "align": "end"
              },
              {
                "label": "Value",
                "align": "end"
              },
              {
                "label": "Value",
                "align": "end"
              },
              {
                "label": "Value",
                "align": "end"
              },
              {
                "label": "Value",
                "align": "end"
              },
              {
                "label": "Value",
                "align": "end"
              },
              {
                "label": "Value",
                "align": "end"
              }
            ],
            "rows": [
              {
                "cells": [
                  "empty",
                  {
                    "text": "Alex"
                  },
                  {
                    "amount": {
                      "value": "10.50",
                      "currency_code": "AUD"
                    }
                  },
                  {
                    "number": "1.5"
                  },
                  {
                    "percent": "0.25"
                  },
                  {
                    "date": "2026-01-31"
                  },
                  {
                    "account": "Expenses :: Food"
                  },
                  {
                    "tag": "trip:example"
                  }
                ],
                "tone": "neutral",
                "target": "alex"
              }
            ],
            "footer": null
          }
        },
        {
          "chart": {
            "title": null,
            "kind": "stacked_bar",
            "series": [
              {
                "label": "Food",
                "points": [
                  {
                    "x": {
                      "date": "2026-01-31"
                    },
                    "y": "10.50"
                  }
                ]
              }
            ],
            "unit": "AUD"
          }
        },
        {
          "transactions": {
            "title": null,
            "groups": [
              {
                "key": "alex",
                "label": "Alex",
                "total": {
                  "value": "10.50",
                  "currency_code": "AUD"
                },
                "items": [
                  {
                    "transaction": {
                      "id": "transaction_1",
                      "date": "2026-01-31",
                      "description": "Haircut",
                      "metadata": [],
                      "reconciliation": "Reconciled",
                      "tags": [],
                      "postings": [],
                      "audit": [],
                      "balanced": true,
                      "reverses": null
                    },
                    "postings": [
                      "posting_1"
                    ],
                    "amount": {
                      "value": "10.50",
                      "currency_code": "AUD"
                    },
                    "note": null
                  }
                ]
              }
            ]
          }
        },
        {
          "note": {
            "text": "Settled monthly.",
            "tone": "neutral"
          }
        }
      ]
    }
  ],
  "warnings": [
    "One transaction has no tag."
  ]
}) satisfies Wire<ReportDocument>;
({
  "format": "beancount",
  "level": "archive",
  "from": "2026-01-31",
  "until": null,
  "query": null
}) satisfies Wire<ExportLedgerArgs>;
({
  "transactions": 1,
  "files": [
    {
      "path": "export.bean",
      "contents": ""
    }
  ],
  "sidecar": "{}"
}) satisfies Wire<ExportedLedger>;
({
  "batch_id": "import_batch_1",
  "lines": [
    {
      "action": "refused",
      "handle": "a1b",
      "date": "2026-01-31",
      "description": "Supermarket",
      "reason": "changed since export"
    }
  ],
  "totals": {
    "edited": 0,
    "created": 0,
    "deleted": 0,
    "skipped": 0,
    "refused": 0
  }
}) satisfies Wire<ApplyReport>;
({
  "id": "profile_1",
  "name": "everyday",
  "importer": "csv",
  "installed": true,
  "config_text": "{\"account\":\"Assets:Cash\",\"header\":{\"lines\":3}}",
  "created_at": "1970-01-01T00:00:00Z"
}) satisfies Wire<ImportProfileInfo>;
({
  "id": "profile_1",
  "name": "everyday",
  "importer": "csv",
  "config": {
    "account": "Assets:Cash",
    "header": {
      "lines": 3
    }
  },
  "created_at": "1970-01-01T00:00:00Z"
}) satisfies Wire<ProfileDetail>;
({
  "name": "everyday",
  "new_name": null,
  "importer": "ofx",
  "config": {
    "account": "Assets:Cash",
    "header": {
      "lines": 3
    }
  }
}) satisfies Wire<UpdateImportProfileArgs>;
({
  "kind": "parsed",
  "directives": 2
}) satisfies Wire<SourceStatusInfo>;
({
  "kind": "failed",
  "reason": "unreadable"
}) satisfies Wire<SourceStatusInfo>;
({
  "kind": "open"
}) satisfies Wire<DeclarationKindInfo>;
({
  "kind": "agreed"
}) satisfies Wire<BalanceCheckStatusInfo>;
({
  "kind": "unchecked",
  "reason": "missing_account"
}) satisfies Wire<BalanceCheckStatusInfo>;
({
  "kind": "create"
}) satisfies Wire<RowFateInfo>;
({
  "kind": "conflict",
  "owners": [
    "transaction_1"
  ]
}) satisfies Wire<RowFateInfo>;
({
  "kind": "stored"
}) satisfies Wire<LegFateInfo>;
({
  "kind": "skipped",
  "cause": "tombstoned"
}) satisfies Wire<LegFateInfo>;
({
  "kind": "complete"
}) satisfies Wire<BatchState>;
({
  "kind": "blocked",
  "dependants": []
}) satisfies Wire<DiscardPreview>;
({
  "kind": "failed",
  "stage": {
    "kind": "source_changed"
  },
  "message": "the source changed",
  "error": null,
  "batch_id": null
}) satisfies Wire<PreviewResult>;
({
  "kind": "failed",
  "stage": {
    "kind": "source_changed"
  },
  "message": "the source changed",
  "error": null,
  "batch_id": null
}) satisfies Wire<CommitResult>;
({
  "kind": "imported",
  "batch_id": "import_batch_1",
  "sources": [],
  "new_transactions": 1,
  "attached_postings": 0,
  "skipped_postings": 0,
  "unresolved_account_postings": 0,
  "unresolved_commodity_postings": 0,
  "other_skipped_postings": 0,
  "skipped_rejected": 0,
  "skips_by_cause": [],
  "unresolved_accounts": [],
  "unresolved_commodities": [],
  "created_tags": [],
  "created_accounts": [],
  "declared": [],
  "balance_checks": [],
  "metadata_fill": null,
  "snapshot": null
}) satisfies Wire<CommitResult>;
({
  "snapshot": null,
  "profiles": [
    {
      "profile": "everyday",
      "importer": "csv",
      "outcome": {
        "status": "committed",
        "result": {
          "batch_id": "import_batch_1",
          "sources": [],
          "new_transactions": 1,
          "attached_postings": 0,
          "skipped_postings": 0,
          "unresolved_account_postings": 0,
          "unresolved_commodity_postings": 0,
          "other_skipped_postings": 0,
          "skipped_rejected": 0,
          "skips_by_cause": [],
          "unresolved_accounts": [],
          "unresolved_commodities": [],
          "created_tags": [],
          "created_accounts": [],
          "declared": [],
          "balance_checks": [],
          "metadata_fill": null,
          "snapshot": null
        },
        "warnings": []
      }
    },
    {
      "profile": "everyday",
      "importer": "csv",
      "outcome": {
        "status": "failed",
        "failure": {
          "stage": {
            "kind": "engine"
          },
          "message": "not found: account_1",
          "error": {
            "kind": "not_found",
            "detail": "account_1"
          },
          "batch_id": "import_batch_2"
        }
      }
    }
  ]
}) satisfies Wire<SyncReport>;
({
  "profile": "everyday",
  "files": [
    {
      "file_name": "june.csv",
      "content": "aW52ZW50ZWQ="
    }
  ]
}) satisfies Wire<PreviewUploadArgs>;
({
  "kind": "unresolved_account",
  "items": [
    "Expenses:Dining"
  ]
}) satisfies Wire<ImportBlocker>;
({
  "id": "token1",
  "kind": "login",
  "name": "laptop",
  "created_at": "1970-01-01T00:00:00Z",
  "last_used_at": "1970-01-01T00:00:00Z",
  "expires_at": "1970-01-01T00:00:00Z"
}) satisfies Wire<TokenInfo>;
({
  "token": "bcm_example",
  "info": {
    "id": "token2",
    "kind": "machine",
    "name": "backup",
    "created_at": "1970-01-01T00:00:00Z",
    "last_used_at": null,
    "expires_at": "1970-01-01T00:00:00Z"
  }
}) satisfies Wire<CreatedToken>;
({
  "name": "backup",
  "expires_at": "1970-01-01T00:00:00Z"
}) satisfies Wire<NewToken>;
({
  "status": "pending"
}) satisfies Wire<DevicePoll>;
({
  "status": "approved",
  "token": "bcl_example",
  "user": "alex"
}) satisfies Wire<DevicePoll>;
({
  "value": null,
  "warnings": [
    {
      "kind": "posting_after_account_closed",
      "account_id": "account_1",
      "message": "Assets:Cash closed on 2026-01-31",
      "amounts": []
    },
    {
      "kind": "unbalanced",
      "account_id": null,
      "message": "unbalanced by 10.50 AUD",
      "amounts": [
        {
          "value": "10.50",
          "currency_code": "AUD"
        }
      ]
    }
  ]
}) satisfies Wire<Reply<null>>;

/** Errors as serde writes them, each with the text Rust displays for it. */
export const errorMessages: { error: Wire<BcError>; message: string }[] = [
{
  "error": {
    "detail": "account_1",
    "kind": "not_found"
  },
  "message": "not found: account_1"
},
{
  "error": {
    "detail": "account_1",
    "kind": "already_closed"
  },
  "message": "account already closed: account_1"
},
{
  "error": {
    "detail": "2 problems, nothing written",
    "kind": "preflight"
  },
  "message": "2 problems, nothing written"
},
{
  "error": {
    "detail": [
      {
        "end": 7,
        "message": "unknown key '@colour'",
        "start": 0
      },
      {
        "end": 9,
        "message": "unclosed group",
        "start": 8
      }
    ],
    "kind": "query"
  },
  "message": "invalid query: unknown key '@colour'; unclosed group"
},
{
  "error": {
    "kind": "signed_out"
  },
  "message": "your sign-in has expired. Open this site in a new tab to sign in, then try again."
},
];
