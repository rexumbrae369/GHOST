// Package openai implements the narrow OpenAI-compatible completion boundary.
package openai
import ( "bytes"; "context"; "encoding/json"; "fmt"; "io"; "net/http" )
type Client struct { BaseURL string; HTTPClient *http.Client }
type request struct { Model string `json:"model"`; Messages []message `json:"messages"`; Stream bool `json:"stream"` }
type message struct { Role string `json:"role"`; Content string `json:"content"` }
type response struct { Model string `json:"model"`; Choices []struct { Message message `json:"message"` } `json:"choices"` }
func (c Client) Complete(ctx context.Context, model, prompt string) (string, error) { body, _ := json.Marshal(request{Model:model,Messages:[]message{{Role:"user",Content:prompt}}}); client:=c.HTTPClient; if client==nil { client=http.DefaultClient }; req, err:=http.NewRequestWithContext(ctx,http.MethodPost,c.BaseURL+"/v1/chat/completions",bytes.NewReader(body)); if err!=nil{return "",err}; req.Header.Set("Content-Type","application/json"); response,err:=client.Do(req); if err!=nil{return "",err}; defer response.Body.Close(); if response.StatusCode/100 != 2 { bytes,_:=io.ReadAll(io.LimitReader(response.Body,8192)); return "",fmt.Errorf("provider returned %s: %s",response.Status,string(bytes)) }; var decoded response; if err:=json.NewDecoder(io.LimitReader(response.Body,1<<20)).Decode(&decoded);err!=nil{return "",err}; if len(decoded.Choices)==0{return "",fmt.Errorf("provider response contains no choices")}; return decoded.Choices[0].Message.Content,nil }
