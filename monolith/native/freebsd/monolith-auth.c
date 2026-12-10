/*
 * monolith-auth: the lock screen's password check on FreeBSD.
 *
 * FreeBSD's pam_unix reads the password hashes from /etc/master.passwd (spwd.db), which only root
 * may read, so a screen locker that runs as you can't check your password (FreeBSD's swaylock is
 * set-user-ID root for that reason). The shell itself isn't: this helper is, and it does one thing.
 * It reads one line (the password) on its input and asks PAM (the "monolith" service, else
 * "login") whether it is the password of the user who RAN it (the real uid, never a name from
 * outside, so it can't be used to try passwords on another account). A wrong one costs two
 * seconds, so it can't be used to guess quickly either. Exit status 0: right; 1: wrong or failed.
 *
 * Installed by Monolith's installer: cc -O2 -o monolith-auth monolith-auth.c -lpam, then
 *   install -o root -g wheel -m 4555 monolith-auth /usr/local/libexec/monolith-auth
 *
 * This file is part of Monolith (GPL-3.0-or-later).
 */
#include <sys/types.h>
#include <security/pam_appl.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static char pass[1024];

/* PAM's questions: the password for a hidden prompt, nothing else */
static int
converse(int n, const struct pam_message **msg, struct pam_response **resp, void *data)
{
	struct pam_response *r;
	int i;

	(void)data;
	if (n <= 0 || n > 32)
		return PAM_CONV_ERR;
	if ((r = calloc(n, sizeof(*r))) == NULL)
		return PAM_BUF_ERR;
	for (i = 0; i < n; i++) {
		if (msg[i]->msg_style != PAM_PROMPT_ECHO_OFF)
			continue;
		if ((r[i].resp = strdup(pass)) == NULL) {
			while (i-- > 0)
				free(r[i].resp);
			free(r);
			return PAM_BUF_ERR;
		}
	}
	*resp = r;
	return PAM_SUCCESS;
}

int
main(void)
{
	struct pam_conv conv = { converse, NULL };
	pam_handle_t *h = NULL;
	struct passwd *pw;
	const char *service;
	size_t n;
	int r;

	if ((pw = getpwuid(getuid())) == NULL)
		return 1;
	if (fgets(pass, sizeof(pass), stdin) == NULL)
		return 1;
	n = strcspn(pass, "\n");
	pass[n] = '\0';
	service = access("/etc/pam.d/monolith", R_OK) == 0 ? "monolith" : "login";
	r = pam_start(service, pw->pw_name, &conv, &h);
	if (r == PAM_SUCCESS)
		r = pam_authenticate(h, 0);
	if (r == PAM_SUCCESS)
		r = pam_acct_mgmt(h, 0);
	if (h != NULL)
		pam_end(h, r);
	explicit_bzero(pass, sizeof(pass));
	if (r != PAM_SUCCESS) {
		sleep(2);
		return 1;
	}
	return 0;
}
