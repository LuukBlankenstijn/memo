package nl.luukblankenstijn.memo

import android.accounts.AbstractAccountAuthenticator
import android.accounts.Account
import android.accounts.AccountAuthenticatorResponse
import android.accounts.AccountManager
import android.app.Service
import android.content.AbstractThreadedSyncAdapter
import android.content.ContentProviderClient
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.SyncResult
import android.os.Bundle
import android.provider.CalendarContract

object CalendarAccount {
    const val TYPE = "nl.luukblankenstijn.memo"
    const val NAME = "memo"
    val account = Account(NAME, TYPE)

    fun ensure(context: Context) {
        val manager = AccountManager.get(context)
        if (manager.getAccountsByType(TYPE).isEmpty()) {
            manager.addAccountExplicitly(account, null, null)
        }
        ContentResolver.setIsSyncable(account, CalendarContract.AUTHORITY, 1)
    }

    fun remove(context: Context) {
        AccountManager.get(context).removeAccountExplicitly(account)
    }
}

class AccountService : Service() {
    private val authenticator by lazy { Authenticator(this) }

    override fun onBind(intent: Intent) = authenticator.iBinder

    private class Authenticator(context: Context) : AbstractAccountAuthenticator(context) {
        override fun editProperties(response: AccountAuthenticatorResponse, accountType: String) = null
        override fun addAccount(response: AccountAuthenticatorResponse, accountType: String, authTokenType: String?, requiredFeatures: Array<out String>?, options: Bundle?) = null
        override fun confirmCredentials(response: AccountAuthenticatorResponse, account: Account, options: Bundle?) = null
        override fun getAuthToken(response: AccountAuthenticatorResponse, account: Account, authTokenType: String, options: Bundle?) = null
        override fun getAuthTokenLabel(authTokenType: String) = null
        override fun updateCredentials(response: AccountAuthenticatorResponse, account: Account, authTokenType: String?, options: Bundle?) = null
        override fun hasFeatures(response: AccountAuthenticatorResponse, account: Account, features: Array<out String>) = null
    }
}

class CalendarSyncService : Service() {
    private val adapter by lazy {
        object : AbstractThreadedSyncAdapter(applicationContext, true) {
            override fun onPerformSync(account: Account, extras: Bundle, authority: String, provider: ContentProviderClient, syncResult: SyncResult) {
                Agenda.sync(context)
            }
        }
    }

    override fun onBind(intent: Intent) = adapter.syncAdapterBinder
}
