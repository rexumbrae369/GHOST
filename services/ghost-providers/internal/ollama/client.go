// Package ollama uses Ollama's local generation endpoint.
package ollama
import ( "bytes"; "context"; "encoding/json"; "net/http" )
type Client struct { BaseURL string; HTTPClient *http.Client }
func (c Client) Complete(ctx context.Context, model, prompt string) (string,error) { body,_:=json.Marshal(map[string]any{"model":model,"prompt":prompt,"stream":false}); req,err:=http.NewRequestWithContext(ctx,http.MethodPost,c.BaseURL+"/api/generate",bytes.NewReader(body)); if err!=nil{return "",err}; req.Header.Set("Content-Type","application/json"); client:=c.HTTPClient;if client==nil{client=http.DefaultClient}; response,err:=client.Do(req);if err!=nil{return "",err};defer response.Body.Close();var decoded struct { Response string `json:"response"` };err=json.NewDecoder(response.Body).Decode(&decoded);return decoded.Response,err }
